//! 导出器插件：注册宏。

/// 注册导出器（默认导出名 `dump`，插件清单按此名引用）。
///
/// 类型需实现 [`tuack_lib::dump::Dumper`] 与 [`Default`]：SDK 在每次调用时新建实例，
/// 编解码、资源代理、日志初始化与错误回传都由 SDK 接手。第二个参数可指定自定义导出名。
///
/// # Examples
///
/// ```no_run
/// use std::path::PathBuf;
/// use tuack_plugin_sdk::{
///     AssetProvider, DumpDocument, Dumper, Error, OutputFile, dumper,
/// };
///
/// #[derive(Default)]
/// struct HelloDumper;
///
/// impl Dumper for HelloDumper {
///     fn dump(
///         &self,
///         _doc: &DumpDocument,
///         _assets: Box<dyn AssetProvider>,
///     ) -> Result<(Vec<OutputFile>, Vec<String>), Error> {
///         Ok((
///             vec![OutputFile::File {
///                 path: PathBuf::from("hello.txt"),
///                 bytes: Box::new(std::io::Cursor::new(b"hello\n".to_vec())),
///             }],
///             Vec::new(),
///         ))
///     }
/// }
///
/// dumper!(HelloDumper);
/// ```
#[macro_export]
macro_rules! dumper {
    ($ty:ty) => {
        $crate::dumper!($ty, dump);
    };
    ($ty:ty, $name:ident) => {
        #[unsafe(no_mangle)]
        pub extern "C" fn $name() -> i32 {
            $crate::__init_logger();
            let input: $crate::Json<$crate::DumpDocument> = match $crate::extism_pdk::input() {
                Ok(input) => input,
                Err(e) => {
                    $crate::__report_error(&e);
                    return -1;
                }
            };
            let dumper = <$ty as ::core::default::Default>::default();
            let (files, warnings) = match <$ty as $crate::Dumper>::dump(
                &dumper,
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
            let output = $crate::DumperOutput { warnings, files };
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
