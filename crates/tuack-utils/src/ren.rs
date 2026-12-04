pub mod lua;
pub mod manifest;
pub mod plugin;
pub mod processors;
pub mod renderers;
pub mod template;
pub mod tools;

use tempfile::TempDir;
use tuack_lib::ren::Renderer;

use crate::prelude::*;

pub(crate) type RendererFactory = fn(Arc<TempDir>) -> Result<Box<dyn Renderer>>;

/// 内置渲染器的注册项：构造名与构造函数，启动时由 [`inventory`] 汇总。
pub(crate) struct RendererRegistration {
    pub name: &'static str,
    pub build: RendererFactory,
}

inventory::collect!(RendererRegistration);
