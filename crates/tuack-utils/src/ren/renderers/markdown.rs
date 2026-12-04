use crate::prelude::*;
use path_slash::PathExt as _;
use std::collections::HashMap;
use tuack_lib::ren::{RenderDocument, Renderer};
use tuack_lib::utils::asset::AssetProvider;
use tuack_lib::utils::output::OutputFile;
use tuack_ng_parser::printers::render_markdown;
use tuack_ng_parser::transform::Transform;

/// Markdown 渲染器
pub struct MarkdownRenderer;

inventory::submit! {
    crate::ren::RendererRegistration {
        name: "markdown",
        build: |_| Ok(Box::new(MarkdownRenderer::new())),
    }
}

impl MarkdownRenderer {
    pub fn new() -> Self {
        Self
    }
}

impl Default for MarkdownRenderer {
    fn default() -> Self {
        Self::new()
    }
}

impl Renderer for MarkdownRenderer {
    fn render(
        &self,
        doc: &RenderDocument,
        assets: Box<dyn AssetProvider>,
    ) -> Result<(PathBuf, Vec<OutputFile>)> {
        let mut files = Vec::new();
        for problem in &doc.problems {
            let mut ast = problem.ast.clone();
            let mut paths = HashMap::new();
            for (uri, asset) in &problem.images {
                let path = super::image_output_path(problem.idx, uri)
                    .with_context(|| format!("图片引用不合法 {}", uri))?;
                paths.insert(uri.clone(), path.clone());
                files.push(OutputFile::File {
                    path: PathBuf::from(&doc.config.day_key).join(&path),
                    bytes: assets.load(*asset)?,
                });
            }
            ast.transform_image_urls(|url| {
                paths
                    .get(url)
                    .map(|path| path.to_slash_lossy().to_string())
                    .unwrap_or_else(|| url.to_string())
            });

            let output = render_markdown(&ast);
            files.push(OutputFile::File {
                path: PathBuf::from(format!("{}/{}.md", doc.config.day_key, problem.meta.name)),
                bytes: Box::new(std::io::Cursor::new(output.into_bytes())),
            });
        }
        Ok((PathBuf::from(&doc.config.day_key), files))
    }
}
