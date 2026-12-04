use tuack_lib::ren::{ProcessorOutput, RenProcessor};
use tuack_ng_parser::ast::Document;
use tuack_ng_parser::ast::block::{BlockKind, HeadingKind, SetextHeading};

use super::ProcessorRegistration;
use crate::prelude::*;

/// 内置处理器：`uoj_title`
pub struct UojTitleProcessor;

inventory::submit! {
    ProcessorRegistration { name: "uoj_title", build: || Box::new(UojTitleProcessor) }
}

impl RenProcessor for UojTitleProcessor {
    fn process(&self, doc: Document) -> Result<ProcessorOutput> {
        let mut ast = doc;
        for block in &mut ast.blocks {
            if let BlockKind::Heading(heading) = &mut block.value {
                match &mut heading.kind {
                    HeadingKind::Atx(level) => {
                        *level = (*level + 1).min(6);
                    }
                    HeadingKind::Setext(setext_heading) => {
                        heading.kind = match setext_heading {
                            SetextHeading::Level1 => HeadingKind::Setext(SetextHeading::Level2),
                            SetextHeading::Level2 => HeadingKind::Atx(3),
                        };
                    }
                }
            }
        }
        Ok(ProcessorOutput {
            ast,
            warnings: Vec::new(),
        })
    }
}
