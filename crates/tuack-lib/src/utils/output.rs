use crate::data::Reader;
use crate::prelude::*;
use crate::utils::asset::{Asset, AssetProvider};

/// 渲染/导出产物。
///
/// 同一批产物中的 `path` 应互不相同；重复路径的行为未定义，不应依赖。
pub enum OutputFile {
    /// 文件：由组件生成的内容，以字节流给出
    File {
        /// 相对路径，如 `img/a.png`、`main.typ`
        path: PathBuf,
        /// 字节流；产物可能很大，不整体读入内存
        bytes: Box<dyn Reader>,
    },
    /// 资源引用：把已有资源整份复制到 `path`，字节不经过组件
    Asset {
        /// 相对路径
        path: PathBuf,
        asset: Asset,
    },
    /// 空目录：确保存在，允许没有文件（如 Arbiter 的 final/players/result）
    Dir(PathBuf),
}

/// 已绑定资源的产物，可直接写入输出目录。
pub enum ResolvedOutputFile {
    File {
        path: PathBuf,
        bytes: Box<dyn Reader>,
    },
    Dir(PathBuf),
}

/// 把 [`OutputFile::Asset`] 解析成可写入的流，其余变体原样通过。
///
/// # Errors
///
/// 资源打不开时返回 `Err`。
pub fn resolve_outputs(
    files: Vec<OutputFile>,
    assets: &dyn AssetProvider,
) -> Result<Vec<ResolvedOutputFile>> {
    files
        .into_iter()
        .map(|file| {
            Ok(match file {
                OutputFile::File { path, bytes } => ResolvedOutputFile::File { path, bytes },
                OutputFile::Asset { path, asset } => {
                    let bytes = assets.load(asset).with_context(|| {
                        format!("无法为产物 {} 打开其引用的资源", path.display())
                    })?;
                    ResolvedOutputFile::File { path, bytes }
                }
                OutputFile::Dir(path) => ResolvedOutputFile::Dir(path),
            })
        })
        .collect()
}
