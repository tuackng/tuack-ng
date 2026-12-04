//! 插件包清单与插件组件的发现、加载。

mod discovery;
pub(crate) mod extism;
mod factory;
pub mod manager;
pub mod manifest;
mod registry;

pub(crate) use registry::Wasm;
mod template;
