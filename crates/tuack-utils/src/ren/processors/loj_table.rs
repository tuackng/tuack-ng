use tuack_lib::ren::{ProcessorOutput, RenProcessor};
use tuack_ng_parser::ast::Document;
use tuack_ng_parser::ast::block::BlockKind;

use super::ProcessorRegistration;
use crate::prelude::*;

/// 内置处理器：`loj_table`
pub struct LojTableProcessor;

inventory::submit! {
    ProcessorRegistration { name: "loj_table", build: || Box::new(LojTableProcessor) }
}

impl RenProcessor for LojTableProcessor {
    fn process(&self, doc: Document) -> Result<ProcessorOutput> {
        let mut ast = doc;
        for block in &mut ast.blocks {
            if let BlockKind::Table(table) = &mut block.value {
                *table = super::loj::loj_unspan(table)?;
            }
        }
        Ok(ProcessorOutput {
            ast,
            warnings: Vec::new(),
        })
    }
}
