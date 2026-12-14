//! 渲染器实现，以及图片路径改写与模板解包。

pub mod markdown;
pub mod typst;

use path_slash::PathExt as _;
use tuack_ng_parser::ast::Document;
use tuack_ng_parser::ast::inline::Image;
use tuack_ng_parser::transform::Transform;
use tuack_ng_parser::visitor::{VisitWith, Visitor};

use crate::prelude::*;
use tuack_lib::ren::AssetDocument;
use tuack_lib::utils::asset::Asset;

use crate::assets::FsAssetProvider;

/// 收集文档中引用的所有图片 URL（去重）
#[derive(Default)]
pub struct ImageCollector {
    pub urls: Vec<String>,
}

impl ImageCollector {
    pub fn collect(doc: &Document) -> Vec<String> {
        let mut collector = ImageCollector::default();
        doc.visit_with(&mut collector);
        collector.urls
    }
}

impl Visitor for ImageCollector {
    fn visit_image(&mut self, image: &Image) {
        if !self.urls.contains(&image.destination) {
            self.urls.push(image.destination.clone());
        }
        self.walk_image(image);
    }
}

/// 重写文档图片引用并返回对应产物路径和资源。
pub(crate) fn prepare_document(
    document: &AssetDocument,
    namespace: &str,
) -> Result<(Document, Vec<(PathBuf, Asset)>)> {
    let mut ast = document.ast.clone();
    let mut paths = IndexMap::new();
    let mut images = Vec::new();
    for (uri, asset) in &document.images {
        let rel = uri
            .strip_prefix("asset://img/")
            .with_context(|| format!("图片引用不合法 {}", uri))?;
        let path = Path::new("img").join(namespace).join(rel);
        paths.insert(uri.as_str(), path.to_slash_lossy().to_string());
        images.push((path, *asset));
    }
    ast.transform_image_urls(|url| paths.get(url).cloned().unwrap_or_else(|| url.to_string()));
    Ok((ast, images))
}

/// 检查并重写文档中的图片 URL，返回 `(重写后的 AST, 资源 URI -> Asset 映射)`
///
/// # Errors
///
/// 存在不以 `img/`（或 `./img/`）开头，或路径落在 `img/` 之外的图片 URL 时返回 `Err`，
/// 消息汇总全部不合法 URL。
pub fn rewrite_images(
    ast: Document,
    problem_dir: &Path,
    assets: &mut FsAssetProvider,
) -> Result<(Document, IndexMap<String, Asset>)> {
    let mut ast = ast;
    let mut images: IndexMap<String, Asset> = IndexMap::new();
    let mut invalid: Vec<String> = Vec::new();
    ast.transform_image_urls(|url| {
        let Some(rel) = url
            .strip_prefix("./img/")
            .or_else(|| url.strip_prefix("img/"))
        else {
            invalid.push(format!("图片 URL {} 不合法，只支持 img/ 下的图片", url));
            return url.to_string();
        };
        let img_base = problem_dir.join("img");
        let rel = match crate::utils::resolve_relative_within(&img_base, Path::new(rel)) {
            Ok(rel) => rel,
            Err(e) => {
                invalid.push(format!("图片 URL {} 不合法：{e:#}", url));
                return url.to_string();
            }
        };
        let uri = format!("asset://img/{}", rel.to_slash_lossy());
        images
            .entry(uri.clone())
            .or_insert_with(|| assets.allocate(img_base.join(&rel)));
        uri
    });
    if !invalid.is_empty() {
        bail!("{}", invalid.join("\n"));
    }
    Ok((ast, images))
}

/// 从 assets store 按 `filelist`（相对路径 -> store 内文件名）解压模板到目标目录
///
/// # Errors
///
/// `filelist` 中的某个 sha256 在所有 assets 目录中都不存在，或创建目录、复制文件失败时返回 `Err`。
pub fn unwrap_template(
    filelist: &IndexMap<String, String>,
    output_dir: &Path,
    assets_dirs: &[PathBuf],
) -> Result<()> {
    fs::create_dir_all(output_dir)?;

    for (relative_path, sha256) in filelist {
        let source_file = find_file_in_store(assets_dirs, sha256)
            .with_context(|| format!("查找文件 {} 失败，sha256 {}", relative_path, sha256))?;

        let target_file = output_dir.join(relative_path);
        if let Some(parent) = target_file.parent() {
            fs::create_dir_all(parent)?;
        }

        fs::copy(&source_file, &target_file).with_context(|| {
            format!(
                "复制文件 {} 到 {} 失败",
                source_file.display(),
                target_file.display()
            )
        })?;
    }

    Ok(())
}

/// 在所有 assets 目录中查找文件（按优先级）
fn find_file_in_store(assets_dirs: &[PathBuf], sha256: &str) -> Result<PathBuf> {
    for assets_dir in assets_dirs {
        let file_path = assets_dir.join("templates").join("store").join(sha256);
        if file_path.exists() && file_path.is_file() {
            return Ok(file_path);
        }
    }

    bail!("在所有 assets 目录中未找到文件 {}", sha256)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::FsAssetProvider;

    #[test]
    fn asset_document_paths_are_scoped_by_namespace() {
        let ast = tuack_ng_parser::parse("![a](asset://img/sub/a.png)");
        let document = AssetDocument {
            ast,
            images: IndexMap::from([("asset://img/sub/a.png".into(), Asset::from(0))]),
        };

        let (ast, images) = prepare_document(&document, "precaution").unwrap();

        assert_eq!(images[0].0, PathBuf::from("img/precaution/sub/a.png"));
        assert_eq!(
            ImageCollector::collect(&ast),
            vec!["img/precaution/sub/a.png"]
        );
    }

    #[test]
    fn image_uris_use_forward_slashes() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("img").join("sub")).unwrap();
        fs::write(dir.path().join("img").join("sub").join("a.png"), []).unwrap();

        let ast = tuack_ng_parser::parse("![a](img/sub/a.png)");
        let (ast, images) = rewrite_images(ast, dir.path(), &mut FsAssetProvider::new()).unwrap();

        assert_eq!(
            images.keys().cloned().collect::<Vec<_>>(),
            vec!["asset://img/sub/a.png".to_string()]
        );
        assert_eq!(
            ImageCollector::collect(&ast),
            vec!["asset://img/sub/a.png".to_string()]
        );
    }
}
