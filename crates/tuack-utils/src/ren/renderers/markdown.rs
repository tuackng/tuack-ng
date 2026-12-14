use crate::prelude::*;
use tuack_lib::ren::{RenderDocument, Renderer};
use tuack_lib::utils::asset::AssetProvider;
use tuack_lib::utils::output::OutputFile;
use tuack_ng_parser::printers::render_markdown;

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
        _assets: Box<dyn AssetProvider>,
    ) -> Result<(PathBuf, Vec<OutputFile>)> {
        let mut files = Vec::new();
        for problem in &doc.problems {
            let (ast, images) =
                super::prepare_document(&problem.document, &problem.idx.to_string())?;
            for (path, asset) in images {
                files.push(OutputFile::Asset {
                    path: PathBuf::from(&doc.config.day_key).join(path),
                    asset,
                });
            }

            let output = render_markdown(&ast);
            files.push(OutputFile::File {
                path: PathBuf::from(format!("{}/{}.md", doc.config.day_key, problem.meta.name)),
                bytes: Box::new(std::io::Cursor::new(output.into_bytes())),
            });
        }
        if let Some(precaution) = &doc.precaution {
            let (ast, images) = super::prepare_document(precaution, "precaution")?;
            for (path, asset) in images {
                files.push(OutputFile::Asset {
                    path: PathBuf::from(&doc.config.day_key).join(path),
                    asset,
                });
            }
            files.push(OutputFile::File {
                path: PathBuf::from(format!("{}/precaution.md", doc.config.day_key)),
                bytes: Box::new(std::io::Cursor::new(render_markdown(&ast).into_bytes())),
            });
        }
        Ok((PathBuf::from(&doc.config.day_key), files))
    }
}
