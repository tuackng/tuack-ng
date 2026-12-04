//! 内置处理器与 extism 处理器插件。

pub mod html_table;
pub mod loj;
pub mod loj_table;
pub mod plugin;
pub mod uoj_title;

use tuack_lib::ren::RenProcessor;

pub(crate) type ProcessorFactory = fn() -> Box<dyn RenProcessor>;

/// 内置处理器的注册项：构造名与构造函数，启动时由 [`inventory`] 汇总。
pub(crate) struct ProcessorRegistration {
    pub name: &'static str,
    pub build: ProcessorFactory,
}

inventory::collect!(ProcessorRegistration);

/// 按名称构造内置处理器，未知时返回 `None`。
pub fn builtin_processor(name: &str) -> Option<Box<dyn RenProcessor>> {
    inventory::iter::<ProcessorRegistration>
        .into_iter()
        .find(|registered| registered.name == name)
        .map(|registered| (registered.build)())
}
