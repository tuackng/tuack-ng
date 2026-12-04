//! 宿主函数导入与封装。

use std::io::Read;
use std::path::Path;

use tuack_lib::data::Reader;
use tuack_lib::utils::asset::{Asset, AssetProvider};

use extism_pdk::{Json, Msgpack, host_fn};
use tuack_lib::plugin::{AssetChunk, AssetError, CommandError, CommandResult, PathError};

/// 宿主提供的 host 函数声明。
///
/// 可恢复失败经 payload 的 `Err` 返回；内存读写或宿主上下文层面的错误会结束整个插件调用。
///
/// # Safety
///
/// 宿主须已注册同名函数，且两侧 ABI 一致；否则行为未定义。本模块的封装依赖该前提。
#[host_fn("extism:host/user")]
unsafe extern "ExtismHost" {
    pub fn asset_open(asset: u64) -> Json<Result<u64, AssetError>>;
    pub fn asset_read(asset_id: u64, len: u64) -> Msgpack<Result<AssetChunk, AssetError>>;
    pub fn asset_close(asset_id: u64);
    pub fn asset_copy(asset: u64, dest: String) -> Json<Result<(), AssetError>>;
    pub fn run_command(
        program: String,
        args: Json<Vec<String>>,
        cwd: Json<String>,
    ) -> Msgpack<Result<CommandResult, CommandError>>;
    pub fn plugin_log(level: i32, msg: String);
    pub fn host_get_path(path: String) -> Json<Result<String, PathError>>;
}

/// 插件侧的资源提供方：把 [`AssetProvider`] 调用转成宿主函数。
#[doc(hidden)]
pub struct HostAssetProvider;

impl AssetProvider for HostAssetProvider {
    fn load(&self, asset: Asset) -> Result<Box<dyn Reader>, extism_pdk::Error> {
        Ok(Box::new(AssetReader::open(asset)?))
    }

    fn copy_to(&self, asset: Asset, dest: &Path) -> Result<(), extism_pdk::Error> {
        let dest = dest
            .to_str()
            .ok_or_else(|| AssetError::InvalidPath("目标路径必须为 UTF-8".into()))?;
        // SAFETY: 该函数由宿主按上面 extern 块声明的签名注册
        let outer = unsafe { asset_copy(asset.raw(), dest.to_string()) }
            .map_err(|e| AssetError::Internal(format!("{e:#}")))?;
        outer.0?;
        Ok(())
    }
}

/// 题目资源流：按 [`Read`] 逐块读取 `Asset` 对应的资源。
struct AssetReader {
    id: u64,
}

impl AssetReader {
    /// 打开 `asset` 代表的资源，返回可读流。
    ///
    /// # Errors
    ///
    /// 本次调用未提供题目资源时返回 [`AssetError::Unavailable`]；资源未登记或打不开时
    /// 返回 [`AssetError::Load`]；宿主侧协议错误包装为 [`AssetError::Internal`]。
    fn open(asset: Asset) -> Result<Self, AssetError> {
        // SAFETY: 该函数由宿主按上面 extern 块声明的签名注册
        let outer = unsafe { asset_open(asset.raw()) }
            .map_err(|e| AssetError::Internal(format!("{e:#}")))?;
        Ok(Self { id: outer.0? })
    }
}

impl Read for AssetReader {
    /// 单次调用最多回传 1 MiB，超出部分留给后续读取；失败统一转成
    /// `std::io::Error::other`。
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        // SAFETY: 该函数由宿主按上面 extern 块声明的签名注册
        let outer = unsafe { asset_read(self.id, buf.len() as u64) }
            .map_err(|e| std::io::Error::other(format!("{e:#}")))?;
        let data = outer.0.map_err(|e| std::io::Error::other(e.to_string()))?.0;
        if data.is_empty() {
            return Ok(0);
        }
        let n = data.len().min(buf.len());
        buf[..n].copy_from_slice(&data[..n]);
        Ok(n)
    }
}

impl Drop for AssetReader {
    fn drop(&mut self) {
        // SAFETY: 该函数由宿主按上面 extern 块声明的签名注册
        unsafe {
            let _ = asset_close(self.id);
        }
    }
}

/// 在宿主侧执行外部命令，返回退出码与输出。
///
/// - `program`：可执行文件名或路径，须在插件清单的命令白名单内
/// - `args`：其余参数
/// - `cwd`：工作目录，须为 [`get_path`] 返回的宿主路径（工作区根为 `get_path("/")`）
///
/// `stdout`/`stderr` 会整份回传；需要大输出时让命令自行写文件。
///
/// # Errors
///
/// 命令未执行时返回 [`CommandError`]；命令完成执行时返回 `Ok`，退出码非零不算错误。
///
/// # Examples
///
/// ```no_run
/// # use tuack_plugin_sdk::{Error, command, get_path};
/// # fn main() -> Result<(), Error> {
/// let cwd = get_path("/tmp")?;
/// let result = command("g++", &["-O2", "-o", "chk", "chk.cpp"], &cwd)?;
/// if result.exit_code != 0 {
///     return Err(Error::msg(String::from_utf8_lossy(&result.stderr).into_owned()));
/// }
/// # Ok(())
/// # }
/// ```
pub fn command(program: &str, args: &[&str], cwd: &str) -> Result<CommandResult, CommandError> {
    let args = Json(args.iter().map(|s| s.to_string()).collect::<Vec<String>>());
    let cwd = Json(cwd.to_string());
    // SAFETY: 该函数由宿主按上面 extern 块声明的签名注册
    let outer = unsafe { run_command(program.to_string(), args, cwd) }
        .map_err(|e| CommandError::Internal(format!("{e:#}")))?;
    outer.0
}

/// 获取 WASI 工作区路径对应的宿主真实文件系统路径（如 `/out` -> 宿主产物目录）。
///
/// 仅覆盖可写工作区（`/` / `/tmp` / `/out`）；只读资源目录 `/assets` 只能在插件内
/// 用 WASI 文件 API 直接读取，不经此函数。
///
/// # Errors
///
/// 路径越出工作区、经软链逃逸、非 UTF-8 或指向只读资源目录时返回 [`PathError::Invalid`]；
/// 宿主侧协议错误包装为 [`PathError::Internal`]。
///
/// # Examples
///
/// ```no_run
/// # use tuack_plugin_sdk::{Error, get_path};
/// # fn main() -> Result<(), Error> {
/// let workspace = get_path("/")?;  // 工作区根
/// let outputs = get_path("/out")?; // 宿主侧产物目录
/// # let _ = (workspace, outputs);
/// # Ok(())
/// # }
/// ```
pub fn get_path(path: &str) -> Result<String, PathError> {
    // SAFETY: 该函数由宿主按上面 extern 块声明的签名注册
    let outer = unsafe { host_get_path(path.to_string()) }
        .map_err(|e| PathError::Internal(format!("{e:#}")))?;
    outer.0
}
