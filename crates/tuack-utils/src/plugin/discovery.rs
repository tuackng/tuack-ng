//! 插件目录扫描与状态记录。

use super::manager::{DISABLED_MARKER, PluginState, PluginStatus, TRUSTED_MARKER};
use super::manifest::{PluginManifest, valid_name};
use super::registry::Registry;
use crate::prelude::*;

fn entries(dir: &Path) -> impl Iterator<Item = PathBuf> + '_ {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(move |entry| match entry {
            Ok(entry) => Some(entry.path()),
            Err(e) => {
                debug!("读取目录条目失败（{}）：{e}", dir.display());
                None
            }
        })
}

pub(super) fn builtin_templates(assets_dirs: &[PathBuf]) -> BTreeMap<String, PathBuf> {
    let mut templates = BTreeMap::new();
    for dir in assets_dirs {
        for path in entries(&dir.join("templates")) {
            if path.extension().is_some_and(|ext| ext == "json")
                && let Some(name) = path.file_stem()
            {
                templates
                    .entry(name.to_string_lossy().into_owned())
                    .or_insert(path);
            }
        }
    }
    templates
}

pub(super) fn discover_packages(plugin_dir: &Path, registry: &mut Registry) -> Vec<PluginStatus> {
    let mut dirs: Vec<_> = entries(plugin_dir)
        .filter(|path| {
            path.is_dir()
                && !path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with('.'))
        })
        .collect();
    dirs.sort();

    let mut statuses = IndexMap::new();
    for dir in dirs {
        let parsed = read_manifest(&dir);
        // 错误会被 move 进 PluginState，先留一份清单给 PluginStatus
        let manifest = parsed.as_ref().ok().cloned();
        let dir_name = dir
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();

        let state = match parsed {
            _ if dir.join(DISABLED_MARKER).is_file() => PluginState::Disabled,
            _ if !dir.join(TRUSTED_MARKER).is_file() => PluginState::Untrusted,
            Err(e) => PluginState::Error(e.context("解析 plugin.toml 失败")),
            Ok(manifest) if !valid_name(&manifest.name) => {
                PluginState::Error(anyhow!("包名 {} 非法", manifest.name))
            }
            Ok(manifest) if manifest.name != dir_name => {
                PluginState::Error(anyhow!("包名 {} 与目录名 {dir_name} 不一致", manifest.name))
            }
            Ok(manifest) => match registry.register(&dir, &manifest) {
                Ok(()) => PluginState::Loaded,
                Err(e) => PluginState::Error(e),
            },
        };
        statuses.insert(
            dir_name.clone(),
            PluginStatus {
                name: dir_name,
                dir,
                state,
                manifest,
            },
        );
    }
    statuses.into_values().collect()
}

fn read_manifest(dir: &Path) -> Result<PluginManifest> {
    let text = fs::read_to_string(dir.join("plugin.toml"))?;
    Ok(toml::from_str(&text)?)
}
