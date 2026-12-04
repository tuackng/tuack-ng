//! 插件包清单（`plugin.toml`）的数据结构。

use crate::prelude::*;

/// 插件包清单（`plugin.toml`）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginManifest {
    /// 包名（须与所在目录同名）
    pub name: String,
    /// 插件版本（SemVer）
    pub version: String,
    /// 插件 API 版本（SemVer）
    ///
    /// 宿主只加载 major 相同、minor 不高于自身的插件，patch 不参与判定
    pub pluginapi: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub authors: Vec<String>,
    #[serde(default)]
    pub license: Option<String>,
    #[serde(default)]
    pub repo_url: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    /// 随包资源目录，映射到插件 WASI 只读路径
    #[serde(default)]
    pub asset_dir: Option<PathBuf>,
    /// wasm 入口文件（相对包目录，全包唯一）；纯模板插件可省略
    #[serde(default)]
    pub entry: Option<PathBuf>,
    /// 发布归档名（供插件市场使用；插件本体不消费）
    #[serde(default)]
    pub artifact_name: Option<String>,
    /// 包提供的组件；同类型内的组件名必须唯一
    pub components: Vec<Component>,
}

/// 一个组件
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Component {
    /// 组件名
    pub name: String,
    #[serde(flatten)]
    pub body: ComponentBody,
}

/// 组件体，按 `type` 区分：可执行组件为 [`WasmComponent`]，模板组件为 [`TemplateComponent`]
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ComponentBody {
    Dumper(WasmComponent),
    Renderer(WasmComponent),
    Processor(WasmComponent),
    RenTemplate(TemplateComponent),
}

/// wasm 可执行组件（dumper / renderer / processor）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WasmComponent {
    /// 导出函数名
    pub func: String,
    /// 是否启用 WASI（插件据此访问宿主映射的工作区）
    #[serde(default)]
    pub wasi: bool,
    /// 允许执行的宿主可执行文件白名单
    #[serde(default)]
    pub command: Vec<String>,
}

/// `ren_template` 组件
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TemplateComponent {
    /// 模板目录（包内相对路径）；省略即空目录
    #[serde(default)]
    pub template: Option<PathBuf>,
    /// 渲染器：本包 renderer 组件名，或 `builtin/<名>`
    pub renderer: String,
    /// 处理器引用列表：本包 processor 组件名，或 `builtin/<名>`
    #[serde(default)]
    pub processors: Vec<String>,
    #[serde(default = "default_use_pretest")]
    pub use_pretest: bool,
    #[serde(default = "default_noi_style")]
    pub noi_style: bool,
    #[serde(default = "default_file_io")]
    pub file_io: bool,
}

fn default_use_pretest() -> bool {
    false
}

fn default_noi_style() -> bool {
    true
}

fn default_file_io() -> bool {
    true
}

/// 判断字符串是否为合法的包名 / 组件名（仅 ASCII 字母数字与 `-`/`_`，避免路径分隔与 `..`）
pub fn valid_name(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// 校验插件声明的 API 版本可被当前宿主加载：major 相同、minor 不高于宿主，patch 不参与判定。
///
/// # Errors
///
/// `required` 不是合法的 SemVer 字符串、major 与 [`tuack_lib::plugin::PLUGIN_API_VERSION`] 不同，
/// 或 minor 高于宿主时返回 `Err`。
pub fn check_plugin_api(required: &str) -> Result<()> {
    let required =
        semver::Version::parse(required).with_context(|| format!("pluginapi {required} 非法"))?;
    let host = semver::Version::parse(tuack_lib::plugin::PLUGIN_API_VERSION)
        .expect("PLUGIN_API_VERSION 必须是合法的 SemVer 字符串");
    if required.major != host.major {
        bail!("插件 API {required} 与宿主 {host} 的大版本不一致");
    }
    if required.minor > host.minor {
        bail!("插件 API {required} 高于宿主 {host}");
    }
    Ok(())
}
