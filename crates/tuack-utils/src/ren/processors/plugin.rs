//! 处理器插件：宿主侧封装。

use std::sync::{Arc, Mutex};

use extism::WasmInput;
use extism::convert::Json;
use extism::{Manifest, Wasm as ExtismWasm};
use tempfile::TempDir;
use tuack_lib::ren::{ProcessorOutput, RenProcessor};
use tuack_ng_parser::ast::Document;

use crate::plugin::Wasm;
use crate::plugin::extism::context::{PluginContext, common_imports};
use crate::plugin::extism::utils::READONLY_ASSET_MOUNT;
use crate::prelude::*;

/// 处理器插件
pub struct PluginProcessor {
    plugin: Mutex<extism::Plugin>,
    function: String,
    tmp: Arc<TempDir>,
    command: Vec<String>,
}

impl PluginProcessor {
    /// 加载 wasm 插件并校验其导出函数存在，同时准备独立的临时工作区
    ///
    /// # Errors
    ///
    /// 创建临时目录、读取 wasm 失败，或插件未导出 `function` 时返回 `Err`。
    pub(crate) fn new(wasm: &Wasm) -> Result<Self> {
        let tmp = Arc::new(
            tempfile::Builder::new()
                .prefix("tuack-ng-proc-")
                .tempdir()
                .context("创建临时目录失败")?,
        );
        let tmp_dir = tmp.path();
        fs::create_dir_all(tmp_dir.join("tmp"))?;

        let mut manifest = Manifest::new([ExtismWasm::data(wasm.read()?)])
            .with_allowed_path(tmp_dir.to_string_lossy().to_string(), "/");
        if let Some(asset_dir) = &wasm.assets {
            manifest = manifest.with_allowed_path(
                format!("ro:{}", asset_dir.to_string_lossy()),
                READONLY_ASSET_MOUNT,
            );
        }
        let function = wasm.spec.func.clone();
        let plugin = extism::Plugin::new(
            WasmInput::Manifest(manifest),
            common_imports(),
            wasm.spec.wasi,
        )
        .map_err(|e| anyhow!(e).context("加载处理器插件失败"))?;
        if !plugin.function_exists(&function) {
            bail!("插件未导出函数 {}", function);
        }
        Ok(Self {
            plugin: Mutex::new(plugin),
            function,
            tmp,
            command: wasm.spec.command.clone(),
        })
    }
}

impl RenProcessor for PluginProcessor {
    fn process(&self, doc: Document) -> Result<ProcessorOutput> {
        let ctx = PluginContext::new(None, self.tmp.path().to_path_buf(), self.command.clone());
        let mut plugin = self
            .plugin
            .lock()
            .map_err(|e| anyhow!("插件锁中毒：{}", e))?;
        let output: Json<ProcessorOutput> = plugin
            .call_with_host_context(&self.function, Json(doc), ctx)
            .map_err(|e| anyhow!(e).context("调用处理器插件失败"))?;
        Ok(output.0)
    }
}
