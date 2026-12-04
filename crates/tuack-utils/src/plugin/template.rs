//! 模板解析与渲染环境构造。

use tempfile::TempDir;

use super::manager::{RenderOptions, RenderSetup};
use super::manifest::TemplateComponent;
use super::registry::{BUILTIN_PACKAGE, Component, Package, Registry, Template};
use crate::prelude::*;
use crate::ren::manifest::TemplateManifest;
use crate::ren::renderers::unwrap_template;

impl Registry {
    /// 解析模板名并构造渲染环境。
    pub fn render_setup(
        &self,
        name: &str,
        tmp: Arc<TempDir>,
        assets_dirs: &[PathBuf],
    ) -> Result<RenderSetup> {
        let (package, template) = self.template(name)?;
        match template {
            Template::Native(path) => self.builtin_template(path, tmp, assets_dirs),
            Template::Wasm(spec) => self.package_template(package, spec, tmp),
        }
    }

    fn builtin_template(
        &self,
        path: &Path,
        tmp: Arc<TempDir>,
        assets_dirs: &[PathBuf],
    ) -> Result<RenderSetup> {
        let spec: TemplateManifest = serde_json::from_str(&fs::read_to_string(path)?)?;
        unwrap_template(&spec.filelist, &tmp.path().join("tmp"), assets_dirs)?;
        let renderer = self
            .renderer_in(BUILTIN_PACKAGE, &spec.target)
            .with_context(|| format!("未知渲染器 {}", spec.target))?
            .build(tmp.clone())?;
        let processors = spec
            .processor
            .iter()
            .map(|name| {
                self.processor_in(BUILTIN_PACKAGE, name)
                    .with_context(|| format!("处理器 {} 不存在", name))?
                    .build()
            })
            .collect::<Result<_>>()?;
        Ok((
            renderer,
            RenderOptions {
                use_pretest: spec.use_pretest,
                noi_style: spec.noi_style,
                file_io: spec.file_io,
            },
            processors,
        ))
    }

    fn package_template(
        &self,
        package: &Package,
        spec: &TemplateComponent,
        tmp: Arc<TempDir>,
    ) -> Result<RenderSetup> {
        let dest = tmp.path().join("tmp");
        match &spec.template {
            Some(dir) => {
                let package_dir = package.dir.as_ref().expect("只有内置包没有模板目录");
                let source = crate::utils::resolve_within(package_dir, dir)
                    .with_context(|| format!("无法解析模板目录（{}）", dir.display()))?;
                copy_template_dir(&source, &dest)?;
            }
            None => fs::create_dir_all(&dest)?,
        }

        let renderer = self
            .template_reference(&package.name, &spec.renderer, |package| &package.renderers)?
            .build(tmp.clone())?;
        let processors = spec
            .processors
            .iter()
            .map(|name| {
                self.template_reference(&package.name, name, |package| &package.processors)?
                    .build()
            })
            .collect::<Result<Vec<_>>>()?;

        Ok((
            renderer,
            RenderOptions {
                use_pretest: spec.use_pretest,
                noi_style: spec.noi_style,
                file_io: spec.file_io,
            },
            processors,
        ))
    }

    /// 模板里的组件引用：裸名只查本包，`builtin/` 前缀查内置包，其他包拒绝。
    pub(super) fn template_reference<C>(
        &self,
        package: &str,
        name: &str,
        maps: impl Fn(&Package) -> &BTreeMap<String, Component<C>>,
    ) -> Result<&Component<C>> {
        let (target, component) = match name.split_once('/') {
            Some((target, component)) => (target, component),
            None => (package, name),
        };
        if target != package && target != BUILTIN_PACKAGE {
            bail!("模板只能引用本包或 {}/ 下的组件：{name}", BUILTIN_PACKAGE);
        }
        Ok(self.in_package(target, component, maps)?.1)
    }
}

fn copy_template_dir(src: &Path, dst: &Path) -> Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        let file_type = entry.file_type()?;
        if file_type.is_dir() {
            copy_template_dir(&from, &to)?;
        } else if file_type.is_file() {
            if let Some(parent) = to.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::copy(&from, &to)
                .with_context(|| format!("复制模板文件失败：{}", from.display()))?;
        } else {
            debug!("跳过模板目录中的非普通文件 {}", from.display());
        }
    }
    Ok(())
}
