//! 各导出器后端。
pub mod arbiter;
pub mod ccr_plus;
pub mod lemon;
pub mod plugin;

use tempfile::TempDir;
use tuack_lib::dump::Dumper;

use crate::prelude::*;

pub(crate) type DumperFactory = fn(Arc<TempDir>, &[PathBuf]) -> Result<Box<dyn Dumper>>;

/// 内置导出器的注册项：构造名与构造函数，启动时由 [`inventory`] 汇总。
pub(crate) struct DumperRegistration {
    pub name: &'static str,
    pub build: DumperFactory,
}

inventory::collect!(DumperRegistration);
