//! extism 插件共用的宿主上下文与 host 函数。

use std::sync::Arc;

use extism::convert::{Json, Msgpack};
use extism::{CurrentPlugin, UserData, Val};
use path_clean::PathClean;

use tuack_lib::plugin::{
    AssetChunk, AssetError, CommandError, CommandResult, OutputSpec, PathError,
};
use tuack_lib::utils::asset::{Asset, AssetProvider};
use tuack_lib::utils::output::OutputFile;

use super::streams::StreamTable;
use super::utils::{guest_path_to_host, is_readonly_asset_path, resolve_guest_path};
use crate::utils::KeepAliveReader;

use crate::prelude::*;

/// 插件调用期间的主机上下文（经 `call_with_host_context` 注入，供 host 函数访问）。
pub(crate) struct PluginContext {
    /// 题目资源提供方；处理器无题目资源时为 `None`
    assets: Option<Arc<dyn AssetProvider>>,
    /// 本次调用内打开的资产流
    streams: StreamTable,
    tmp_dir: PathBuf,
    /// 允许执行的宿主可执行文件白名单
    command: Vec<String>,
}

impl PluginContext {
    pub(crate) fn new(
        assets: Option<Arc<dyn AssetProvider>>,
        tmp_dir: PathBuf,
        command: Vec<String>,
    ) -> Self {
        Self {
            assets,
            streams: StreamTable::new(),
            tmp_dir,
            command,
        }
    }

    /// 打开 `asset` 代表的资源，返回流句柄。
    fn open_asset(&mut self, asset: Asset) -> Result<u64, AssetError> {
        let assets = self.assets.clone().ok_or(AssetError::Unavailable)?;
        let stream = assets
            .load(asset)
            .map_err(|e| AssetError::Load(format!("{e:#}")))?;
        Ok(self.streams.insert(stream))
    }

    /// 读取资产的一段，读到 EOF 返回空。
    fn read_asset(&mut self, asset_id: u64, len: u64) -> Result<Vec<u8>, AssetError> {
        self.streams.read(asset_id, len)
    }

    /// 关闭资产句柄。
    fn close_asset(&mut self, asset_id: u64) {
        self.streams.close(asset_id);
    }

    /// 把 `asset` 整份复制到 `dest` 对应的 WASI 文件（不参与产物回传）；
    /// 只读资源挂载不可作为目标。
    fn copy_asset(&self, asset: Asset, dest: &str) -> Result<(), AssetError> {
        if is_readonly_asset_path(dest) {
            return Err(AssetError::InvalidPath(format!(
                "只读资源目录不可写入 {dest}"
            )));
        }
        let host_dest = resolve_guest_path(&self.tmp_dir, dest)
            .map_err(|e| AssetError::InvalidPath(format!("{e:#}")))?;
        let assets = self.assets.clone().ok_or(AssetError::Unavailable)?;
        assets
            .copy_to(asset, &host_dest)
            .map_err(|e| AssetError::Load(format!("{e:#}")))?;
        Ok(())
    }

    /// 执行宿主命令（受白名单约束）。
    ///
    /// 可恢复失败（白名单、cwd、进程未启动）返回 `Err(CommandError)`；
    /// 命令完成执行（无论退出码为何）则返回 `Ok(CommandResult)`。
    fn run_command(
        &self,
        program: &str,
        args: &[String],
        cwd: &str,
    ) -> Result<CommandResult, CommandError> {
        if !self.command.iter().any(|c| c == "*" || c == program) {
            return Err(CommandError::NotAllowed(program.to_string()));
        }
        let cwd = self
            .resolve_cwd(cwd)
            .map_err(|e| CommandError::InvalidCwd(format!("{e:#}")))?;
        let mut cmd = std::process::Command::new(program);
        cmd.args(args);
        cmd.current_dir(cwd);
        let output = match cmd.output() {
            Ok(output) => output,
            Err(e) => {
                return Err(CommandError::SpawnFailed {
                    program: program.to_string(),
                    message: e.to_string(),
                });
            }
        };
        Ok(CommandResult {
            exit_code: output.status.code().unwrap_or(-1),
            stdout: output.stdout,
            stderr: output.stderr,
        })
    }

    /// 把插件传入的 `cwd` 限定在工作区内：必须是 [`get_path`] 返回的宿主绝对路径，且位于工作区内。
    fn resolve_cwd(&self, cwd: &str) -> Result<PathBuf> {
        let path = Path::new(cwd);
        if !path.is_absolute() {
            bail!("工作目录必须是宿主绝对路径 {cwd}");
        }
        let cleaned = path.clean();
        let Ok(rel) = cleaned.strip_prefix(&self.tmp_dir) else {
            bail!("工作目录越出工作区 {cwd}");
        };
        crate::utils::resolve_within(&self.tmp_dir, rel)
    }
}

/// 取当前调用的主机上下文并执行 `f`，返回值原样带出（`f` 返回后 `plugin` 的借用才结束）。
fn with_context<T>(
    plugin: &mut CurrentPlugin,
    f: impl FnOnce(&mut PluginContext) -> T,
) -> Result<T> {
    let ctx = plugin.host_context::<PluginContext>()?;
    Ok(f(ctx))
}

fn asset_open(
    plugin: &mut CurrentPlugin,
    inputs: &[Val],
    outputs: &mut [Val],
    _user_data: UserData<()>,
) -> Result<(), extism::Error> {
    let raw: u64 = plugin.memory_get_val(&inputs[0])?;
    let outcome = with_context(plugin, |ctx| ctx.open_asset(Asset::from(raw)))?;
    plugin.memory_set_val(&mut outputs[0], Json(outcome))?;
    Ok(())
}

fn asset_read(
    plugin: &mut CurrentPlugin,
    inputs: &[Val],
    outputs: &mut [Val],
    _user_data: UserData<()>,
) -> Result<(), extism::Error> {
    let asset_id: u64 = plugin.memory_get_val(&inputs[0])?;
    let len: u64 = plugin.memory_get_val(&inputs[1])?;
    // 资产块走 msgpack + `AssetChunk` 的字节串通道。
    let outcome = with_context(plugin, |ctx| ctx.read_asset(asset_id, len).map(AssetChunk))?;
    plugin.memory_set_val(&mut outputs[0], Msgpack(outcome))?;
    Ok(())
}

fn asset_close(
    plugin: &mut CurrentPlugin,
    inputs: &[Val],
    _outputs: &mut [Val],
    _user_data: UserData<()>,
) -> Result<(), extism::Error> {
    let asset_id: u64 = plugin.memory_get_val(&inputs[0])?;
    with_context(plugin, |ctx| ctx.close_asset(asset_id))?;
    Ok(())
}

fn asset_copy(
    plugin: &mut CurrentPlugin,
    inputs: &[Val],
    outputs: &mut [Val],
    _user_data: UserData<()>,
) -> Result<(), extism::Error> {
    let raw: u64 = plugin.memory_get_val(&inputs[0])?;
    let dest: String = plugin.memory_get_val(&inputs[1])?;
    let outcome = with_context(plugin, |ctx| ctx.copy_asset(Asset::from(raw), &dest))?;
    plugin.memory_set_val(&mut outputs[0], Json(outcome))?;
    Ok(())
}

fn run_command(
    plugin: &mut CurrentPlugin,
    inputs: &[Val],
    outputs: &mut [Val],
    _user_data: UserData<()>,
) -> Result<(), extism::Error> {
    let program: String = plugin.memory_get_val(&inputs[0])?;
    let args: Json<Vec<String>> = plugin.memory_get_val(&inputs[1])?;
    let cwd: Json<String> = plugin.memory_get_val(&inputs[2])?;
    // 命令输出同样走 msgpack 的字节串通道
    let outcome = with_context(plugin, |ctx| ctx.run_command(&program, &args.0, &cwd.0))?;
    plugin.memory_set_val(&mut outputs[0], Msgpack(outcome))?;
    Ok(())
}

fn get_path(
    plugin: &mut CurrentPlugin,
    inputs: &[Val],
    outputs: &mut [Val],
    _user_data: UserData<()>,
) -> Result<(), extism::Error> {
    let path: String = plugin.memory_get_val(&inputs[0])?;
    let outcome = if is_readonly_asset_path(&path) {
        Err(PathError::Invalid(format!(
            "只读资源目录不可解析为宿主路径 {path}"
        )))
    } else {
        with_context(plugin, |ctx| guest_path_to_host(&ctx.tmp_dir, &path))?
    };
    plugin.memory_set_val(&mut outputs[0], Json(outcome))?;
    Ok(())
}

/// 构造所有插件共用的 host 函数（日志 + 资产 + 命令 + 路径）。
pub(crate) fn common_imports() -> Vec<extism::Function> {
    vec![
        super::log_import(),
        extism::Function::new(
            "asset_open",
            [extism::PTR],
            [extism::PTR],
            UserData::default(),
            asset_open,
        )
        .with_namespace(extism::EXTISM_USER_MODULE),
        extism::Function::new(
            "asset_read",
            [extism::PTR, extism::PTR],
            [extism::PTR],
            UserData::default(),
            asset_read,
        )
        .with_namespace(extism::EXTISM_USER_MODULE),
        extism::Function::new(
            "asset_close",
            [extism::PTR],
            [],
            UserData::default(),
            asset_close,
        )
        .with_namespace(extism::EXTISM_USER_MODULE),
        extism::Function::new(
            "asset_copy",
            [extism::PTR, extism::PTR],
            [extism::PTR],
            UserData::default(),
            asset_copy,
        )
        .with_namespace(extism::EXTISM_USER_MODULE),
        extism::Function::new(
            "run_command",
            [extism::PTR, extism::PTR, extism::PTR],
            [extism::PTR],
            UserData::default(),
            run_command,
        )
        .with_namespace(extism::EXTISM_USER_MODULE),
        extism::Function::new(
            "host_get_path",
            [extism::PTR],
            [extism::PTR],
            UserData::default(),
            get_path,
        )
        .with_namespace(extism::EXTISM_USER_MODULE),
    ]
}

/// 把回传的 `OutputSpec` 转成宿主 `OutputFile`：资产从 `AssetProvider` 重新打开（host-to-host），
/// 文件从插件 WASI 工作区 `/out` 打开；`keepalive` 保证临时目录存活到流被消费。
pub(crate) fn specs_to_outputs(
    specs: Vec<OutputSpec>,
    assets: &dyn AssetProvider,
    out_dir: &Path,
    keepalive: Arc<tempfile::TempDir>,
) -> Result<Vec<OutputFile>> {
    let base = out_dir.clean();
    let mut files = Vec::new();
    for spec in specs {
        match spec {
            OutputSpec::Asset { path, asset } => {
                let rel = crate::utils::resolve_relative_within(&base, &path)
                    .with_context(|| format!("无法解析产物路径（{}）", path.display()))?;
                let stream = assets
                    .load(asset)
                    .with_context(|| format!("无法为产物 {} 打开其引用的资源", rel.display()))?;
                files.push(OutputFile::File {
                    path: rel,
                    bytes: stream,
                });
            }
            OutputSpec::File { path } => {
                let rel = crate::utils::resolve_relative_within(&base, &path)
                    .with_context(|| format!("无法解析产物路径（{}）", path.display()))?;
                let absolute = base.join(&rel);
                let file = std::fs::File::open(&absolute)
                    .with_context(|| format!("打开产物文件失败（{}）", absolute.display()))?;
                files.push(OutputFile::File {
                    path: rel,
                    bytes: Box::new(KeepAliveReader::new(file, keepalive.clone())),
                });
            }
            OutputSpec::Dir(path) => {
                let rel = crate::utils::resolve_relative_within(&base, &path)
                    .with_context(|| format!("无法解析产物路径（{}）", path.display()))?;
                files.push(OutputFile::Dir(rel));
            }
        }
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tuack_lib::data::Reader;

    fn test_context(dir: &Path) -> PluginContext {
        PluginContext::new(None, dir.to_path_buf(), vec!["typst".to_string()])
    }

    /// 桩资源提供方：任意资源都返回同一段字节。
    struct StubAssets(Vec<u8>);

    impl AssetProvider for StubAssets {
        fn load(&self, _asset: Asset) -> Result<Box<dyn Reader>> {
            Ok(Box::new(std::io::Cursor::new(self.0.clone())))
        }

        fn copy_to(&self, asset: Asset, dest: &Path) -> Result<()> {
            let mut src = self.load(asset)?;
            if let Some(parent) = dest.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let mut file = std::fs::File::create(dest)?;
            std::io::copy(&mut src, &mut file)?;
            Ok(())
        }
    }

    /// 桩资源提供方：打开必定失败。
    struct FailingAssets;

    impl AssetProvider for FailingAssets {
        fn load(&self, _asset: Asset) -> Result<Box<dyn Reader>> {
            Err(anyhow::anyhow!("打开资源失败"))
        }

        fn copy_to(&self, _asset: Asset, _dest: &Path) -> Result<()> {
            unreachable!("load 已失败")
        }
    }

    fn context_with_assets(dir: &Path, bytes: Vec<u8>) -> PluginContext {
        let assets: Arc<dyn AssetProvider> = Arc::new(StubAssets(bytes));
        PluginContext::new(Some(assets), dir.to_path_buf(), Vec::new())
    }

    #[test]
    fn asset_reads_to_eof_then_closes() {
        let tmp = tempfile::tempdir().unwrap();
        let mut ctx = context_with_assets(tmp.path(), vec![1, 2, 3, 4, 5]);

        let id = ctx.open_asset(Asset::from(0)).unwrap();
        assert_eq!(ctx.read_asset(id, 3).unwrap(), vec![1, 2, 3]);
        assert_eq!(ctx.read_asset(id, 3).unwrap(), vec![4, 5]);
        assert_eq!(ctx.read_asset(id, 3).unwrap(), Vec::<u8>::new());

        ctx.close_asset(id);
        assert_eq!(ctx.read_asset(id, 1), Err(AssetError::InvalidHandle(id)));
    }

    #[test]
    fn asset_read_clamps_requested_len() {
        const CHUNK: usize = 1024 * 1024;
        let tmp = tempfile::tempdir().unwrap();
        let mut ctx = context_with_assets(tmp.path(), vec![7; CHUNK + 4]);

        // 单次读取不超过 1 MiB；未钳制时 `vec![0u8; u64::MAX as usize]` 会直接 abort
        let id = ctx.open_asset(Asset::from(0)).unwrap();
        assert_eq!(ctx.read_asset(id, u64::MAX).unwrap().len(), CHUNK);
        assert_eq!(ctx.read_asset(id, u64::MAX).unwrap().len(), 4);
    }

    #[test]
    fn asset_open_reports_load_failure() {
        let tmp = tempfile::tempdir().unwrap();
        let assets: Arc<dyn AssetProvider> = Arc::new(FailingAssets);
        let mut ctx = PluginContext::new(Some(assets), tmp.path().to_path_buf(), Vec::new());

        assert!(matches!(
            ctx.open_asset(Asset::from(0)),
            Err(AssetError::Load(_))
        ));
    }

    #[test]
    fn asset_access_without_provider_is_recoverable() {
        let tmp = tempfile::tempdir().unwrap();
        let mut ctx = test_context(tmp.path());

        assert_eq!(ctx.open_asset(Asset::from(0)), Err(AssetError::Unavailable));
    }

    #[test]
    fn copy_asset_writes_into_workspace_and_rejects_escape() {
        let tmp = tempfile::tempdir().unwrap();
        let ctx = context_with_assets(tmp.path(), b"hello".to_vec());

        let asset = Asset::from(0);
        ctx.copy_asset(asset, "/tmp/a.txt").unwrap();
        assert_eq!(
            std::fs::read(tmp.path().join("tmp/a.txt")).unwrap(),
            b"hello"
        );

        assert!(matches!(
            ctx.copy_asset(asset, "../x"),
            Err(AssetError::InvalidPath(_))
        ));
        // 只读资源挂载：不得把 WASI 视图里的只读路径改道写成工作区内的同名子目录
        assert!(matches!(
            ctx.copy_asset(asset, "/assets/a.txt"),
            Err(AssetError::InvalidPath(_))
        ));
        assert!(!tmp.path().join("assets").exists());
    }

    #[test]
    fn resolve_cwd_maps_host_path_inside_workspace() {
        let tmp = tempfile::tempdir().unwrap();
        let ctx = test_context(tmp.path());

        // `get_path("/")` 的返回值：工作区根
        assert_eq!(
            ctx.resolve_cwd(&tmp.path().to_string_lossy()).unwrap(),
            tmp.path()
        );
        assert_eq!(
            ctx.resolve_cwd(&tmp.path().join("out/x").to_string_lossy())
                .unwrap(),
            tmp.path().join("out/x")
        );
    }

    #[test]
    fn resolve_cwd_rejects_non_workspace_host_paths() {
        let tmp = tempfile::tempdir().unwrap();
        let ctx = test_context(tmp.path());

        // 非宿主绝对路径
        assert!(ctx.resolve_cwd("").is_err());
        assert!(ctx.resolve_cwd("out/x").is_err());
        assert!(ctx.resolve_cwd("../x").is_err());
        // 工作区外的宿主路径，含只读资源挂载的 WASI 拼写
        assert!(ctx.resolve_cwd("/tmp").is_err());
        assert!(ctx.resolve_cwd("/etc").is_err());
        assert!(ctx.resolve_cwd("/assets").is_err());
        assert!(ctx.resolve_cwd("/assets/x").is_err());
        assert!(ctx.resolve_cwd("/../../etc").is_err());
    }

    #[test]
    fn run_command_enforces_whitelist() {
        let tmp = tempfile::tempdir().unwrap();
        let ctx = test_context(tmp.path());
        let cwd = tmp.path().to_string_lossy().to_string();

        assert!(matches!(
            ctx.run_command("sh", &[], &cwd),
            Err(CommandError::NotAllowed(_))
        ));
    }
}
