//! Tuack-NG 处理器 / 渲染器 / 导出器插件的 Rust SDK。
//!
//! - [`Processor`] / [`processor!`](crate::processor!)：处理题目 AST
//! - [`Renderer`] / [`renderer!`](crate::renderer!)：渲染题面
//! - [`Dumper`] / [`dumper!`](crate::dumper!)：导出到评测系统
//!
//! 三个 trait 都由 `tuack-lib` 定义，本 crate 只重导出；宏负责编解码、资源代理、
//! 内存与错误处理。类型需实现 trait 与 [`Default`]，SDK 在每次调用时新建实例。
//!
//! 题目资源经 trait 方法的 `assets` 参数（[`AssetProvider`]）取得；要把资源整份落到
//! 组件可见的路径（如 `/tmp`）而不经过 wasm 内存，用 [`AssetProvider::copy_to`]。
//! 把未读过的流放进
//! [`OutputFile::File`] 返回时，SDK 只回传句柄，宿主从流的当前位置继续拷贝，因此
//! 不要提前 `read`——那样产物会从读到的地方开始。
//!
//! # Examples
//!
//! 一个最小处理器插件（编译目标 `wasm32-wasip1`）：
//! ```ignore
//! #![no_main]
//! use tuack_plugin_sdk::{processor, Document, Error, Processor, ProcessorOutput};
//!
//! #[derive(Default)]
//! struct MyProcessor;
//!
//! impl Processor for MyProcessor {
//!     fn process(&self, doc: Document) -> Result<ProcessorOutput, Error> {
//!         Ok(ProcessorOutput {
//!             ast: doc,
//!             warnings: Vec::new(),
//!         })
//!     }
//! }
//!
//! processor!(MyProcessor);
//! ```

pub use extism_pdk;
pub use extism_pdk::{Error, Json, host_fn};
pub use log;
pub use tuack_lib::dump::{
    DumpCase, DumpChecker, DumpConfig, DumpDocument, DumpProblem, DumpSample, DumpSubtask,
    ScorePolicy,
};
pub use tuack_lib::plugin::{
    AssetChunk, AssetError, CommandError, CommandResult, DumperOutput, OutputSpec, PathError,
    RendererOutput,
};
pub use tuack_lib::ren::{
    DateInfo, Problem, ProblemMeta, ProblemType, ProcessorOutput, RenConfig, RenParams,
    RenderDocument, SupportLanguage,
};
pub use tuack_lib::utils::asset::Asset;
pub use tuack_lib::utils::output::OutputFile;
pub use tuack_ng_parser::ast::Document;

mod dumper;
mod host;
mod logger;
mod output;
mod processor;
mod renderer;

pub use tuack_lib::dump::Dumper;
pub use tuack_lib::ren::{RenProcessor as Processor, Renderer};
pub use tuack_lib::utils::asset::AssetProvider;

pub use host::{HostAssetProvider, command, get_path};
pub use logger::__init_logger;
pub use output::__to_specs;

/// 将错误回传给宿主（供 [`processor!`](crate::processor!) /
/// [`renderer!`](crate::renderer!) / [`dumper!`](crate::dumper!) 宏内部使用）。
#[doc(hidden)]
pub fn __report_error(e: &extism_pdk::Error) {
    let err = format!("{:?}", e);
    let mem = extism_pdk::Memory::from_bytes(&err).unwrap();
    // SAFETY: `mem` 指向本次分配的错误字符串；`Memory` 不在 Drop 时释放，函数返回后偏移仍然
    // 有效，宿主随后读取。
    unsafe {
        extism_pdk::extism::error_set(mem.offset());
    }
}

#[cfg(test)]
mod tests {
    use semver::Version;

    /// SDK 版本与宿主插件 API 版本须 major.minor 一致（patch 可独立升）：插件清单里的
    /// `pluginapi` 写 SDK 版本，宿主判定兼容性时忽略 patch。
    #[test]
    fn sdk_version_matches_plugin_api() {
        let sdk = Version::parse(env!("CARGO_PKG_VERSION")).unwrap();
        let api = Version::parse(tuack_lib::plugin::PLUGIN_API_VERSION).unwrap();
        assert_eq!((sdk.major, sdk.minor), (api.major, api.minor));
    }
}
