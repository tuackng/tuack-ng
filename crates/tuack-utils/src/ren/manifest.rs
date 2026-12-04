use crate::prelude::{Deserialize, IndexMap, Serialize};

/// 模板清单（`<assets_dir>/templates/<name>.json`）
///
/// 三个布尔字段给出模板的渲染默认值，可被工程 day/contest 配置覆盖。
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct TemplateManifest {
    /// 默认是否包含预测试点
    #[serde(default = "default_use_pretest")]
    pub use_pretest: bool,
    /// 默认是否采用 NOI 风格（按测试点计分，而非子任务）
    #[serde(default = "default_noi_style")]
    pub noi_style: bool,
    /// 默认是否使用文件 IO（否则为标准 IO）
    #[serde(default = "default_file_io")]
    pub file_io: bool,
    /// 内置渲染器的注册名
    #[serde(deserialize_with = "renderer_name")]
    pub target: String,
    /// 模板文件清单：相对路径 -> assets store 内的内容文件名（sha256）
    #[serde(default)]
    pub filelist: IndexMap<String, String>,
    /// 渲染前按序应用的内置处理器名；顺序影响变换结果
    #[serde(default)]
    pub processor: Vec<String>,
}

fn renderer_name<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    let name = String::deserialize(deserializer)?;
    if inventory::iter::<super::RendererRegistration>
        .into_iter()
        .any(|registered| registered.name == name)
    {
        Ok(name)
    } else {
        Err(serde::de::Error::custom(format!("未知渲染器 {name}")))
    }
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
