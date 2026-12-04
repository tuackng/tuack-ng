//! 渲染器插件：注册宏。

/// 注册渲染器（默认导出名 `render`，插件清单按此名引用）。
///
/// 类型需实现 [`tuack_lib::ren::Renderer`] 与 [`Default`]：SDK 在每次调用时新建实例，
/// 编解码、资源代理、日志初始化与错误回传都由 SDK 接手。第二个参数可指定自定义导出名。
///
/// # Examples
///
/// ```no_run
/// use std::path::PathBuf;
/// use tuack_plugin_sdk::{
///     AssetProvider, Error, OutputFile, RenderDocument, Renderer, renderer,
/// };
///
/// #[derive(Default)]
/// struct OnePage;
///
/// impl Renderer for OnePage {
///     fn render(
///         &self,
///         _doc: &RenderDocument,
///         _assets: Box<dyn AssetProvider>,
///     ) -> Result<(PathBuf, Vec<OutputFile>), Error> {
///         Ok((
///             PathBuf::from("main.txt"),
///             vec![OutputFile::File {
///                 path: PathBuf::from("main.txt"),
///                 bytes: Box::new(std::io::Cursor::new(b"rendered\n".to_vec())),
///             }],
///         ))
///     }
/// }
///
/// renderer!(OnePage);
/// ```
#[macro_export]
macro_rules! renderer {
    ($ty:ty) => {
        $crate::renderer!($ty, render);
    };
    ($ty:ty, $name:ident) => {
        #[unsafe(no_mangle)]
        pub extern "C" fn $name() -> i32 {
            $crate::__init_logger();
            let input: $crate::Json<$crate::RenderDocument> = match $crate::extism_pdk::input() {
                Ok(input) => input,
                Err(e) => {
                    $crate::__report_error(&e);
                    return -1;
                }
            };
            let renderer = <$ty as ::core::default::Default>::default();
            let (main, files) = match <$ty as $crate::Renderer>::render(
                &renderer,
                &input.0,
                ::std::boxed::Box::new($crate::HostAssetProvider),
            ) {
                Ok(x) => x,
                Err(e) => {
                    $crate::__report_error(&e);
                    return -1;
                }
            };
            let files = match $crate::__to_specs(files) {
                Ok(x) => x,
                Err(e) => {
                    $crate::__report_error(&e);
                    return -1;
                }
            };
            let output = $crate::RendererOutput { main, files };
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
