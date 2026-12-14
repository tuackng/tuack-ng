//! Tuack-NG 插件 Rust SDK。
//!
//! 用 Rust 实现 Tuack-NG 的处理器、渲染器或导出器，编译为 WebAssembly 动态库，
//! 在插件清单 `plugin.toml` 中按名声明组件；宿主加载后按需调用。本 SDK 负责跨边界
//! 编解码、资源代理、日志转发与错误回传，插件只需实现对应 trait。
//!
//! # 三类组件
//!
//! | 扩展什么 | 实现 trait | 注册宏 |
//! | --- | --- | --- |
//! | 变换题面 AST | [`Processor`] | [`processor!`](crate::processor!) |
//! | 渲染题面 | [`Renderer`] | [`renderer!`](crate::renderer!) |
//! | 导出到评测系统 | [`Dumper`] | [`dumper!`](crate::dumper!) |
//!
//! 类型需实现 `Default`；宿主每次调用新建实例，不保留跨调用状态。
//!
//! 每个组件对应一个导出函数；具体实现方法详见对应文件。
//!
//! # 宿主能力
//!
//! 插件只能访问自己的 WASI 工作区；其余能力都经宿主代理，用法见各自文档：
//!
//! - 题目资源：[`AssetProvider`]
//! - 产物：[`OutputFile`]
//! - 外部命令：[`command`]
//! - 路径：[`get_path`]
//! - 日志：[`log`]
//!
//! # 错误处理
//!
//! trait 方法返回 `Result`：`Err` 会让本次调用失败，错误文本转给宿主。
//!
//! 建议用 `wasm32-wasip1` 编译；清单中声明组件的 `type` 与 `func`，并让 `pluginapi`
//! 与本 SDK 版本一致。

pub use extism_pdk;
pub use extism_pdk::{Error, Json, host_fn};
pub use log;
pub use tuack_lib::dump::{
    DumpCase, DumpChecker, DumpConfig, DumpDocument, DumpProblem, DumpSample, DumpSubtask,
    ScorePolicy,
};
pub use tuack_lib::memory::{MemoryLimit, Unit};
pub use tuack_lib::plugin::{
    AssetChunk, AssetError, CommandError, CommandResult, DumperOutput, OutputSpec, PathError,
    RendererOutput,
};
pub use tuack_lib::ren::{
    AssetDocument, DateInfo, Problem, ProblemMeta, ProblemType, ProcessorOutput, RenConfig,
    RenParams, RenderDocument, SupportLanguage,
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
