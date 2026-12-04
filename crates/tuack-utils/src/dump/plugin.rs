//! 导出器插件：宿主侧封装。

use std::sync::{Arc, Mutex};

use extism::convert::Json;
use extism::{Manifest, Wasm as ExtismWasm, WasmInput};
use tempfile::TempDir;

use tuack_lib::dump::{DumpDocument, Dumper};
use tuack_lib::plugin::DumperOutput;
use tuack_lib::utils::asset::AssetProvider;
use tuack_lib::utils::output::OutputFile;

use crate::plugin::Wasm;
use crate::prelude::*;

use crate::plugin::extism::context::{PluginContext, common_imports, specs_to_outputs};
use crate::plugin::extism::utils::READONLY_ASSET_MOUNT;

/// 导出器插件：在宿主内加载 wasm 并实现 [`Dumper`]
///
/// 宿主把临时目录映射为插件内的 `/`（`/out` 为产物工作区），插件声明 `wasi` 时才启用
/// WASI 文件访问；插件返回产物描述列表与警告，资产流由宿主直接取用（host-to-host）。
pub struct PluginDumper {
    plugin: Mutex<extism::Plugin>,
    function: String,
    tmp: Arc<TempDir>,
    command: Vec<String>,
}

impl PluginDumper {
    /// 构造导出器插件，同时准备 WASI 工作目录
    ///
    /// # Errors
    ///
    /// 读取 wasm、创建临时子目录失败，或插件未导出 `function` 时返回 `Err`。
    pub(crate) fn new(wasm: &Wasm, tmp: Arc<TempDir>) -> Result<Self> {
        let tmp_dir = tmp.path();
        fs::create_dir_all(tmp_dir.join("tmp"))?;
        fs::create_dir_all(tmp_dir.join("out"))?;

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
        .map_err(|e| anyhow!(e).context("加载导出器插件失败"))?;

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

impl Dumper for PluginDumper {
    /// 插件锁中毒，或插件回传的产物描述越过工作区（`/out`）、引用不存在的资产流时返回
    /// `Err`；插件调用本身的失败见 [`Dumper::dump`]。
    fn dump(
        &self,
        doc: &DumpDocument,
        assets: Box<dyn AssetProvider>,
    ) -> Result<(Vec<OutputFile>, Vec<String>)> {
        let out_dir = self.tmp.path().join("out");

        let assets: Arc<dyn AssetProvider> = Arc::from(assets);
        let ctx = PluginContext::new(
            Some(assets.clone()),
            self.tmp.path().to_path_buf(),
            self.command.clone(),
        );

        let mut plugin = self
            .plugin
            .lock()
            .map_err(|e| anyhow!("插件锁中毒：{}", e))?;
        let output: Json<DumperOutput> = plugin
            .call_with_host_context(&self.function, Json(doc), ctx)
            .map_err(|e| anyhow!(e).context("调用导出器插件失败"))?;

        let files = specs_to_outputs(output.0.files, assets.as_ref(), &out_dir, self.tmp.clone())?;

        Ok((files, output.0.warnings))
    }
}
