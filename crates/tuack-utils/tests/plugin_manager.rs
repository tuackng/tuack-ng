use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use tempfile::TempDir;
use tuack_lib::plugin::PLUGIN_API_VERSION;
use tuack_utils::plugin::manager::{DISABLED_MARKER, PluginManager, PluginState, TRUSTED_MARKER};

fn write_package(root: &Path, name: &str, components: &str) -> PathBuf {
    write_package_as(root, name, name, components)
}

fn write_package_as(root: &Path, dir: &str, name: &str, components: &str) -> PathBuf {
    let dir = root.join(dir);
    fs::create_dir(&dir).unwrap();
    fs::write(
        dir.join("plugin.toml"),
        format!(
            "name = '{name}'\nversion = '1.0.0'\npluginapi = '{PLUGIN_API_VERSION}'\n{components}"
        ),
    )
    .unwrap();
    fs::write(dir.join(TRUSTED_MARKER), "").unwrap();
    dir
}

fn template(name: &str, renderer: &str) -> String {
    format!("[[components]]\nname = '{name}'\ntype = 'ren_template'\nrenderer = '{renderer}'\n")
}

#[test]
fn discovery_records_markers_and_invalid_packages() {
    let root = TempDir::new().unwrap();
    let root = root.path();

    let disabled = write_package(root, "alpha", "components = []");
    fs::write(disabled.join(DISABLED_MARKER), "").unwrap();
    let untrusted = write_package(root, "beta", "components = []");
    fs::remove_file(untrusted.join(TRUSTED_MARKER)).unwrap();
    fs::create_dir(root.join("broken")).unwrap();
    fs::write(root.join("broken").join(TRUSTED_MARKER), "").unwrap();
    write_package(root, "invalid.name", "components = []");
    write_package_as(root, "mismatch", "other", "components = []");
    fs::create_dir(root.join(".in-progress")).unwrap();

    let manager = PluginManager::discover(&[], root);
    let names: Vec<_> = manager
        .plugin_statuses()
        .iter()
        .map(|s| s.name.as_str())
        .collect();
    assert_eq!(
        names,
        ["alpha", "beta", "broken", "invalid.name", "mismatch"]
    );
    assert!(matches!(
        manager.plugin("alpha").unwrap().state,
        PluginState::Disabled
    ));
    assert_eq!(manager.plugin("alpha").unwrap().dir, disabled);
    assert!(matches!(
        manager.plugin("beta").unwrap().state,
        PluginState::Untrusted
    ));
    assert_eq!(manager.failed_plugins().next().unwrap().name, "broken");
}

#[test]
fn same_component_name_in_different_packages_is_allowed_and_listed_qualified() {
    let root = TempDir::new().unwrap();
    let root = root.path();
    write_package(root, "first", &template("shared", "markdown"));
    write_package(
        root,
        "second",
        &(template("free", "markdown") + &template("shared", "markdown")),
    );
    let last = write_package(
        root,
        "last",
        &format!(
            "entry = 'main.wasm'\n{}[[components]]\nname = 'shared'\ntype = 'dumper'\nfunc = 'dump'\n",
            template("free", "markdown")
        ),
    );
    fs::write(last.join("main.wasm"), []).unwrap();
    let manager = PluginManager::discover(&[], root);

    for name in ["first", "second", "last"] {
        assert!(matches!(
            manager.plugin(name).unwrap().state,
            PluginState::Loaded
        ));
    }

    // 模板 free、shared 都各由两个包提供，列表逐组列出全限定名
    assert_eq!(
        manager.template_names(),
        [
            "free (last/free, second/free)",
            "shared (first/shared, second/shared)",
        ]
    );
    // 导出器 shared 只有 last 提供
    let dumpers = manager.dumper_names();
    assert!(dumpers.is_sorted());
    assert!(dumpers.iter().any(|name| name.starts_with("shared (")));

    // 预检查：存在为 true，不存在为 false，非法或歧义为 Err
    assert!(manager.check_dumper("shared").is_ok());
    assert!(manager.check_dumper("nope").is_err());
    assert!(manager.check_dumper("a/b/c").is_err());
    assert!(manager.check_template("shared").is_err());
    assert!(manager.check_template("nope").is_err());

    // 裸名歧义在调用点报错，并列出候选
    let err = manager
        .renderer("shared", Arc::new(TempDir::new().unwrap()))
        .err()
        .unwrap();
    let message = format!("{err:#}");
    assert!(message.contains("有歧义"));
    assert!(message.contains("first/shared"));
    assert!(message.contains("second/shared"));
}

#[test]
fn builtin_template_uses_first_asset_directory_and_reads_manifest_on_request() {
    let root = TempDir::new().unwrap();
    let dirs = [root.path().join("high"), root.path().join("low")];
    for dir in &dirs {
        fs::create_dir_all(dir.join("templates")).unwrap();
    }
    let path = dirs[0].join("templates/demo.json");
    fs::write(&path, "invalid").unwrap();
    fs::write(
        dirs[1].join("templates/demo.json"),
        r#"{"target":"markdown"}"#,
    )
    .unwrap();
    let manager = PluginManager::discover(&dirs, &root.path().join("absent"));
    let tmp = Arc::new(TempDir::new().unwrap());
    manager.check_template("demo").unwrap();
    assert!(manager.renderer("demo", tmp.clone()).is_err());
    fs::write(
        path,
        r#"{"target":"markdown","use_pretest":true,"processor":["uoj_title"]}"#,
    )
    .unwrap();
    let (_, options, processors) = manager.renderer("demo", tmp).unwrap();
    assert!(options.use_pretest);
    assert_eq!(processors.len(), 1);
}

#[test]
fn template_references_are_package_local_and_checked_before_use() {
    let root = TempDir::new().unwrap();
    let provider = write_package(
        root.path(),
        "provider",
        "entry = 'entry.wasm'\n[[components]]\nname = 'custom'\ntype = 'renderer'\nfunc = 'render'",
    );
    fs::write(provider.join("entry.wasm"), []).unwrap();
    write_package(root.path(), "consumer", &template("foreign", "custom"));
    let manager = PluginManager::discover(&[], root.path());
    assert!(matches!(
        manager.plugin("consumer").unwrap().state,
        PluginState::Loaded
    ));
    let err = manager.check_template("foreign").err().unwrap();
    assert!(format!("{err:#}").contains("包 consumer 没有组件 custom"));
    let err = manager
        .renderer("foreign", Arc::new(TempDir::new().unwrap()))
        .err()
        .unwrap();
    assert!(format!("{err:#}").contains("包 consumer 没有组件 custom"));
}

#[test]
fn template_renderer_must_be_local_or_builtin() {
    let root = TempDir::new().unwrap();
    write_package(
        root.path(),
        "a",
        "[[components]]\nname = 'ok'\ntype = 'ren_template'\nrenderer = 'builtin/markdown'\n",
    );
    write_package(
        root.path(),
        "b",
        "[[components]]\nname = 'bare'\ntype = 'ren_template'\nrenderer = 'markdown'\n",
    );
    write_package(
        root.path(),
        "c",
        "[[components]]\nname = 'foreign'\ntype = 'ren_template'\nrenderer = 'a/ok'\n",
    );
    let manager = PluginManager::discover(&[], root.path());

    manager
        .renderer("ok", Arc::new(TempDir::new().unwrap()))
        .unwrap();

    let err = manager.check_template("bare").err().unwrap();
    assert!(format!("{err:#}").contains("包 b 没有组件 markdown"));
    let err = manager
        .renderer("bare", Arc::new(TempDir::new().unwrap()))
        .err()
        .unwrap();
    assert!(format!("{err:#}").contains("包 b 没有组件 markdown"));

    let err = manager
        .renderer("foreign", Arc::new(TempDir::new().unwrap()))
        .err()
        .unwrap();
    assert!(format!("{err:#}").contains("只能引用本包或 builtin/"));
}

#[test]
fn same_name_wasm_components_build_in_their_own_domains() {
    let root = TempDir::new().unwrap();
    let package = write_package(
        root.path(),
        "pkg",
        r#"
entry = "module.wat"
[[components]]
name = "shared"
type = "renderer"
func = "render"
[[components]]
name = "shared"
type = "processor"
func = "process"
[[components]]
name = "shared"
type = "dumper"
func = "dump"
[[components]]
name = "shared"
type = "ren_template"
renderer = "shared"
processors = ["shared"]
template = "files"
"#,
    );
    fs::write(
        package.join("module.wat"),
        r#"(module
        (func (export "render") (result i32) i32.const 0)
        (func (export "process") (result i32) i32.const 0)
        (func (export "dump") (result i32) i32.const 0))"#,
    )
    .unwrap();
    fs::create_dir(package.join("files")).unwrap();
    fs::write(package.join("files/main.txt"), "template").unwrap();
    let manager = PluginManager::discover(&[], root.path());
    let tmp = Arc::new(TempDir::new().unwrap());
    let (_, _, processors) = manager.renderer("shared", tmp.clone()).unwrap();
    assert_eq!(processors.len(), 1);
    assert_eq!(
        fs::read_to_string(tmp.path().join("tmp/main.txt")).unwrap(),
        "template"
    );
    manager.dumper("shared", tmp.clone()).unwrap();

    fs::write(
        package.join("module.wat"),
        r#"(module (func (export "render") (result i32) i32.const 0))"#,
    )
    .unwrap();
    let error = manager.renderer("shared", tmp.clone()).err().unwrap();
    assert_eq!(error.to_string(), "插件未导出函数 process");
    let error = manager.dumper("shared", tmp).err().unwrap();
    assert_eq!(error.to_string(), "插件未导出函数 dump");
}
