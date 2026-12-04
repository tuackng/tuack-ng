//! 处理器插件：注册宏。

/// 注册处理器（默认导出名 `process`，插件清单按此名引用）。
///
/// 类型需实现 [`tuack_lib::ren::RenProcessor`] 与 [`Default`]：SDK 在每次调用时新建实例，
/// 编解码、日志初始化与错误回传都由 SDK 接手。第二个参数可指定自定义导出名。
///
/// # Examples
///
/// ```no_run
/// use tuack_plugin_sdk::{Document, Error, Processor, ProcessorOutput, processor};
///
/// #[derive(Default)]
/// struct Noop;
///
/// impl Processor for Noop {
///     fn process(&self, doc: Document) -> Result<ProcessorOutput, Error> {
///         Ok(ProcessorOutput {
///             ast: doc,
///             warnings: Vec::new(),
///         })
///     }
/// }
///
/// processor!(Noop);
/// ```
#[macro_export]
macro_rules! processor {
    ($ty:ty) => {
        $crate::processor!($ty, process);
    };
    ($ty:ty, $name:ident) => {
        #[unsafe(no_mangle)]
        pub extern "C" fn $name() -> i32 {
            $crate::__init_logger();
            let input: $crate::Json<$crate::Document> = match $crate::extism_pdk::input() {
                Ok(input) => input,
                Err(e) => {
                    $crate::__report_error(&e);
                    return -1;
                }
            };
            let processor = <$ty as ::core::default::Default>::default();
            let output = match <$ty as $crate::Processor>::process(&processor, input.0) {
                Ok(output) => output,
                Err(e) => {
                    $crate::__report_error(&e);
                    return -1;
                }
            };
            match $crate::extism_pdk::output($crate::Json(output)) {
                Ok(()) => 0,
                Err(e) => {
                    $crate::__report_error(&e);
                    -1
                }
            }
        }
    };
}
