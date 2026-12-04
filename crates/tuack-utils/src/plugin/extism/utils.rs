//! 插件工作区路径与只读资源挂载的辅助判断。

use crate::prelude::*;
use tuack_lib::plugin::PathError;

/// 只读资源挂载点：各插件工厂把包的 `asset_dir` 挂到 `with_allowed_path(..., "/assets")`。
///
/// 该挂载点位于工作区之外，`host_get_path`、`run_command` 的 `cwd` 与 `asset_copy` 的目标都不接受。
pub(crate) const READONLY_ASSET_MOUNT: &str = "/assets";

/// 判断 WASI 风格路径是否落在只读资源挂载下（`/assets` 或 `/assets/...`）。
pub(crate) fn is_readonly_asset_path(path: &str) -> bool {
    path == READONLY_ASSET_MOUNT
        || path
            .strip_prefix(READONLY_ASSET_MOUNT)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// 把 WASI 风格路径（可能带前导 `/`）解析到 `base` 下；越出 `base` 或经符号链接逃逸则报错。
pub(super) fn resolve_guest_path(base: &Path, rel: &str) -> Result<PathBuf> {
    let stripped = rel.strip_prefix('/').unwrap_or(rel);
    crate::utils::resolve_within(base, Path::new(stripped))
        .with_context(|| format!("无法解析工作区路径（{rel}）"))
}

/// 同上，并转成交给插件的 UTF-8 宿主路径；非 UTF-8 时返回 [`PathError::Invalid`]。
pub(super) fn guest_path_to_host(base: &Path, rel: &str) -> Result<String, PathError> {
    let resolved =
        resolve_guest_path(base, rel).map_err(|e| PathError::Invalid(format!("{e:#}")))?;
    resolved.into_os_string().into_string().map_err(|raw| {
        PathError::Invalid(format!(
            "工作区路径 {} 不是 UTF-8",
            Path::new(&raw).display()
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readonly_asset_mount_is_recognized() {
        assert!(is_readonly_asset_path("/assets"));
        assert!(is_readonly_asset_path("/assets/img/a.png"));
        assert!(!is_readonly_asset_path("/assetsx"));
        assert!(!is_readonly_asset_path("/tmp/assets"));
    }

    // macOS 的 APFS 拒绝非 UTF-8 文件名，无法构造这个前提；在能构造的平台（Linux）上验证。
    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn guest_path_to_host_reports_non_utf8_as_recoverable() {
        use std::os::unix::ffi::OsStrExt;

        let tmp = tempfile::tempdir().unwrap();
        // 工作区根自身含非法 UTF-8（例如 TMPDIR 指向这样的目录）
        let base = tmp.path().join(std::ffi::OsStr::from_bytes(b"ws\xff"));
        std::fs::create_dir(&base).unwrap();

        assert!(matches!(
            guest_path_to_host(&base, "a.txt"),
            Err(PathError::Invalid(_))
        ));
    }
}
