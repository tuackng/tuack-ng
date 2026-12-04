//! 插件发现与按名实例化的公共入口。

use tempfile::TempDir;
use tuack_lib::dump::Dumper;
use tuack_lib::ren::{RenProcessor, Renderer};

use super::discovery;
use super::manifest::PluginManifest;
use super::registry::Registry;
use crate::prelude::*;

pub use super::manifest::{check_plugin_api, valid_name};

/// 插件状态
#[derive(Debug)]
pub enum PluginState {
    /// 未信任（没有 `.trusted`，不加载）
    Untrusted,
    /// 已禁用（有 `.disabled`，不加载）
    Disabled,
    /// 已加载（正常）
    Loaded,
    /// 加载失败
    Error(anyhow::Error),
}

impl PluginState {
    /// 判断是否加载失败
    pub fn is_error(&self) -> bool {
        matches!(self, PluginState::Error(_))
    }
}

/// 一个已发现插件的状态
#[derive(Debug)]
pub struct PluginStatus {
    /// 包名，与插件目录同名
    pub name: String,
    /// 插件目录
    pub dir: PathBuf,
    pub state: PluginState,
    /// 已解析的清单（解析失败或未尝试时为 `None`）
    pub manifest: Option<PluginManifest>,
}

impl PluginStatus {
    /// 返回失败原因；仅在错误状态下为 `Some`
    pub fn reason(&self) -> Option<&anyhow::Error> {
        match &self.state {
            PluginState::Error(reason) => Some(reason),
            _ => None,
        }
    }
}

/// 禁用标记文件名（存在于插件目录时禁用）
pub const DISABLED_MARKER: &str = ".disabled";
/// 信任标记文件名（存在于插件目录时视为已信任）
pub const TRUSTED_MARKER: &str = ".trusted";

/// 渲染配置（模板默认值，可被工程 day/contest 覆盖）
#[derive(Debug, Clone, Copy)]
pub struct RenderOptions {
    pub use_pretest: bool,
    pub noi_style: bool,
    pub file_io: bool,
}

/// 渲染所需：渲染器、渲染配置与处理器链。
pub type RenderSetup = (Box<dyn Renderer>, RenderOptions, Vec<Box<dyn RenProcessor>>);

/// 保存一次发现得到的插件状态与可用组件，按名称构造渲染环境与导出器。
pub struct PluginManager {
    registry: Registry,
    statuses: Vec<PluginStatus>,
    assets_dirs: Vec<PathBuf>,
    plugin_dir: PathBuf,
}

impl PluginManager {
    /// 按 `assets_dirs` 的优先顺序登记自带模板，使用模板时才读取清单。
    /// 插件按目录名排序；包名须与目录名一致，校验失败的包记入
    /// [`PluginState::Error`]，其余插件继续发现。
    pub fn discover(assets_dirs: &[PathBuf], plugin_dir: &Path) -> Self {
        let mut registry = Registry::new(discovery::builtin_templates(assets_dirs));
        let statuses = discovery::discover_packages(plugin_dir, &mut registry);
        Self {
            registry,
            statuses,
            assets_dirs: assets_dirs.to_vec(),
            plugin_dir: plugin_dir.to_owned(),
        }
    }

    /// 返回全部已发现插件的状态（含加载成功与失败）
    pub fn plugin_statuses(&self) -> &[PluginStatus] {
        &self.statuses
    }

    /// 按包名查找插件状态（清单解析失败时 `name` 为目录名兜底）。
    ///
    /// # Errors
    ///
    /// 包名不在已发现列表中时返回 `Err`：被禁用、未信任或跳过加载的包也在列表内，
    /// 因此「查到」不等于「已加载」。
    pub fn plugin(&self, name: &str) -> Result<&PluginStatus> {
        self.statuses
            .iter()
            .find(|s| s.name == name)
            .with_context(|| format!("未找到插件 {}", name))
    }

    /// 迭代所有加载失败（[`PluginState::Error`]）的插件状态
    pub fn failed_plugins(&self) -> impl Iterator<Item = &PluginStatus> {
        self.statuses.iter().filter(|s| s.state.is_error())
    }

    /// 返回用户插件目录
    pub fn plugins_dir(&self) -> &Path {
        &self.plugin_dir
    }

    /// 模板存在且其引用的组件可解析时返回 `Ok(())`。
    ///
    /// # Errors
    ///
    /// `name` 非法、不存在、有歧义，或模板引用的组件不存在时返回 `Err`。
    pub fn check_template(&self, name: &str) -> Result<()> {
        self.registry.check_template(name)
    }

    /// 名称命中导出器时返回 `Ok(())`。
    ///
    /// # Errors
    ///
    /// `name` 非法、不存在或有歧义时返回 `Err`。
    pub fn check_dumper(&self, name: &str) -> Result<()> {
        self.registry.check_dumper(name)
    }

    /// 按名称排序，包含自带模板与插件模板。
    pub fn template_names(&self) -> Vec<String> {
        self.registry.template_names()
    }

    /// 按名称排序，包含内置导出器与插件导出器。
    pub fn dumper_names(&self) -> Vec<String> {
        self.registry.dumper_names()
    }

    /// 构造渲染器、渲染配置与处理器链；会先把模板文件落到 `tmp/tmp`，再实例化插件。
    ///
    /// # Errors
    ///
    /// 模板名不存在（既非自带模板也非插件 `ren_template` 组件），或模板清单解析、模板落盘、
    /// 渲染器与处理器实例化失败时返回 `Err`。
    pub fn renderer(&self, name: &str, tmp: Arc<TempDir>) -> Result<RenderSetup> {
        self.registry.render_setup(name, tmp, &self.assets_dirs)
    }

    /// 按注册名构造导出器。
    ///
    /// # Errors
    ///
    /// 名字未命中内置与插件导出器，或插件包/组件解析、wasm 加载失败时返回 `Err`。
    pub fn dumper(&self, name: &str, tmp: Arc<TempDir>) -> Result<Box<dyn Dumper>> {
        self.registry.dumper(name)?.build(tmp, &self.assets_dirs)
    }
}
