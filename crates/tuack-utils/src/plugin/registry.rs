//! 组件登记与按名寻址。

use super::manifest::{
    ComponentBody, PluginManifest, TemplateComponent, WasmComponent, check_plugin_api, valid_name,
};
use crate::dump::{DumperFactory, DumperRegistration};
use crate::prelude::*;
use crate::ren::processors::{ProcessorFactory, ProcessorRegistration};
use crate::ren::{RendererFactory, RendererRegistration};
use crate::utils::resolve_within;

/// 内置组件所在的保留包名
pub(super) const BUILTIN_PACKAGE: &str = "builtin";

/// 一个包：插件包，或编译进宿主的内置实现。
pub(super) struct Package {
    pub name: String,
    /// 插件目录；内置包为 `None`
    pub dir: Option<PathBuf>,
    pub renderers: BTreeMap<String, Component<RendererFactory>>,
    pub processors: BTreeMap<String, Component<ProcessorFactory>>,
    pub dumpers: BTreeMap<String, Component<DumperFactory>>,
    pub templates: BTreeMap<String, Template>,
}

impl Package {
    fn empty(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            dir: None,
            renderers: BTreeMap::new(),
            processors: BTreeMap::new(),
            dumpers: BTreeMap::new(),
            templates: BTreeMap::new(),
        }
    }
}

/// 一个 wasm 组件的构造数据：路径在登记时解析完毕。
pub(crate) struct Wasm {
    pub(crate) wasm: PathBuf,
    pub(crate) assets: Option<PathBuf>,
    pub(crate) spec: WasmComponent,
}

impl Wasm {
    pub(crate) fn read(&self) -> Result<Vec<u8>> {
        fs::read(&self.wasm)
            .with_context(|| format!("读取插件 wasm（{}）失败", self.wasm.display()))
    }
}

/// 可执行组件的来源。
pub(super) enum Component<B> {
    /// 编译进宿主的实现
    Native(B),
    /// 插件包声明的 wasm 组件
    Wasm(Wasm),
}

/// 模板组件的来源。
pub(super) enum Template {
    /// 自带模板清单，路径相对 assets 目录
    Native(PathBuf),
    /// 插件包声明的模板组件
    Wasm(TemplateComponent),
}

/// 已登记的包，按包名索引。
pub(super) struct Registry {
    packages: BTreeMap<String, Package>,
}

impl Registry {
    /// 登记内置组件与自带模板。
    pub fn new(builtin_templates: BTreeMap<String, PathBuf>) -> Self {
        let mut builtin = Package::empty(BUILTIN_PACKAGE);
        for registered in inventory::iter::<RendererRegistration> {
            assert!(
                builtin
                    .renderers
                    .insert(
                        registered.name.to_owned(),
                        Component::Native(registered.build)
                    )
                    .is_none(),
                "内置渲染器重复登记 {}",
                registered.name
            );
        }
        for registered in inventory::iter::<ProcessorRegistration> {
            assert!(
                builtin
                    .processors
                    .insert(
                        registered.name.to_owned(),
                        Component::Native(registered.build)
                    )
                    .is_none(),
                "内置处理器重复登记 {}",
                registered.name
            );
        }
        for registered in inventory::iter::<DumperRegistration> {
            assert!(
                builtin
                    .dumpers
                    .insert(
                        registered.name.to_owned(),
                        Component::Native(registered.build)
                    )
                    .is_none(),
                "内置导出器重复登记 {}",
                registered.name
            );
        }
        for (name, path) in builtin_templates {
            builtin.templates.insert(name, Template::Native(path));
        }

        let mut registry = Self {
            packages: BTreeMap::new(),
        };
        registry.add_package(builtin);
        registry
    }

    /// 校验并登记一个插件包。整包校验通过后才写入注册表。
    pub fn register(&mut self, dir: &Path, manifest: &PluginManifest) -> Result<()> {
        semver::Version::parse(&manifest.version).context("插件 version 非法")?;
        check_plugin_api(&manifest.pluginapi)?;

        if manifest.name == BUILTIN_PACKAGE {
            bail!("包名 {} 为保留名", BUILTIN_PACKAGE);
        }
        if self.packages.contains_key(&manifest.name) {
            bail!("包名 {} 已被占用", manifest.name);
        }
        let entry = resolve_entry(dir, manifest)?;
        let assets = resolve_assets(dir, manifest)?;
        validate_template_dirs(dir, manifest)?;

        let wasm_component = |spec: &WasmComponent| -> Result<Wasm> {
            Ok(Wasm {
                wasm: entry.clone().context("有可执行组件但未声明 entry")?,
                assets: assets.clone(),
                spec: spec.clone(),
            })
        };

        let mut package = Package {
            name: manifest.name.clone(),
            dir: Some(dir.to_owned()),
            renderers: BTreeMap::new(),
            processors: BTreeMap::new(),
            dumpers: BTreeMap::new(),
            templates: BTreeMap::new(),
        };

        for component in &manifest.components {
            let name = &component.name;
            if !valid_name(name) {
                bail!("组件名 {} 非法", name);
            }
            match &component.body {
                ComponentBody::Renderer(spec) => {
                    if package
                        .renderers
                        .insert(name.clone(), Component::Wasm(wasm_component(spec)?))
                        .is_some()
                    {
                        bail!("渲染器 {name} 在包内重名");
                    }
                }
                ComponentBody::Processor(spec) => {
                    if package
                        .processors
                        .insert(name.clone(), Component::Wasm(wasm_component(spec)?))
                        .is_some()
                    {
                        bail!("处理器 {name} 在包内重名");
                    }
                }
                ComponentBody::Dumper(spec) => {
                    if package
                        .dumpers
                        .insert(name.clone(), Component::Wasm(wasm_component(spec)?))
                        .is_some()
                    {
                        bail!("导出器 {name} 在包内重名");
                    }
                }
                ComponentBody::RenTemplate(spec) => {
                    if package
                        .templates
                        .insert(name.clone(), Template::Wasm(spec.clone()))
                        .is_some()
                    {
                        bail!("模板 {name} 在包内重名");
                    }
                }
            }
        }

        self.add_package(package);
        Ok(())
    }

    fn add_package(&mut self, package: Package) {
        self.packages.insert(package.name.clone(), package);
    }

    pub fn dumper(&self, name: &str) -> Result<&Component<DumperFactory>> {
        self.resolve(name, |package| &package.dumpers)
            .map(|(_, component)| component)
            .with_context(|| format!("查找导出器 {name} 失败"))
    }

    pub fn template(&self, name: &str) -> Result<(&Package, &Template)> {
        self.resolve(name, |package| &package.templates)
            .with_context(|| format!("查找模板 {name} 失败"))
    }

    /// 模板存在且其引用的渲染器、处理器都可解析时返回 `Ok(())`。
    ///
    /// # Errors
    ///
    /// `name` 非法、不存在、有歧义，或模板引用的组件不存在时返回 `Err`。
    pub fn check_template(&self, name: &str) -> Result<()> {
        let (package, template) = self
            .resolve(name, |package| &package.templates)
            .with_context(|| format!("查找模板 {name} 失败"))?;
        if let Template::Wasm(spec) = template {
            self.template_reference(&package.name, &spec.renderer, |package| &package.renderers)?;
            for processor in &spec.processors {
                self.template_reference(&package.name, processor, |package| &package.processors)?;
            }
        }
        Ok(())
    }

    /// 名称命中导出器时返回 `Ok(())`。
    ///
    /// # Errors
    ///
    /// `name` 非法、不存在或有歧义时返回 `Err`。
    pub fn check_dumper(&self, name: &str) -> Result<()> {
        self.resolve(name, |package| &package.dumpers)
            .map(|_| ())
            .with_context(|| format!("查找导出器 {name} 失败"))
    }

    fn resolve<T>(
        &self,
        name: &str,
        maps: impl Fn(&Package) -> &BTreeMap<String, T>,
    ) -> Result<(&Package, &T), ResolveError> {
        if let Some((package, component)) = name.split_once('/') {
            if !valid_name(package) || !valid_name(component) {
                return Err(ResolveError::InvalidName {
                    name: name.to_owned(),
                });
            }
            let package =
                self.packages
                    .get(package)
                    .ok_or_else(|| ResolveError::PackageNotFound {
                        package: package.to_owned(),
                    })?;
            let component =
                maps(package)
                    .get(component)
                    .ok_or_else(|| ResolveError::ComponentNotFound {
                        package: package.name.clone(),
                        component: component.to_owned(),
                    })?;
            return Ok((package, component));
        }

        let matches: Vec<(&Package, &T)> = self
            .packages
            .values()
            .filter_map(|package| {
                maps(package)
                    .get(name)
                    .map(|component| (package, component))
            })
            .collect();
        match matches.len() {
            0 => Err(ResolveError::NotFound {
                name: name.to_owned(),
            }),
            1 => {
                let (package, component) = matches[0];
                Ok((package, component))
            }
            _ => {
                let mut candidates: Vec<String> = matches
                    .iter()
                    .map(|(package, _)| format!("{}/{}", package.name, name))
                    .collect();
                candidates.sort();
                Err(ResolveError::Ambiguous {
                    name: name.to_owned(),
                    candidates,
                })
            }
        }
    }

    pub fn renderer_in(
        &self,
        package: &str,
        component: &str,
    ) -> Result<&Component<RendererFactory>> {
        self.in_package(package, component, |package| &package.renderers)
            .map(|(_, component)| component)
            .with_context(|| format!("查找渲染器 {package}/{component} 失败"))
    }

    pub fn processor_in(
        &self,
        package: &str,
        component: &str,
    ) -> Result<&Component<ProcessorFactory>> {
        self.in_package(package, component, |package| &package.processors)
            .map(|(_, component)| component)
            .with_context(|| format!("查找处理器 {package}/{component} 失败"))
    }

    /// 按给定的包名与组件名精确查找。
    pub(super) fn in_package<T>(
        &self,
        package: &str,
        component: &str,
        maps: impl Fn(&Package) -> &BTreeMap<String, T>,
    ) -> Result<(&Package, &T), ResolveError> {
        let package = self
            .packages
            .get(package)
            .ok_or_else(|| ResolveError::PackageNotFound {
                package: package.to_owned(),
            })?;
        let component =
            maps(package)
                .get(component)
                .ok_or_else(|| ResolveError::ComponentNotFound {
                    package: package.name.clone(),
                    component: component.to_owned(),
                })?;
        Ok((package, component))
    }

    fn display_names<T>(&self, pick: fn(&Package) -> &BTreeMap<String, T>) -> Vec<String> {
        let mut owners: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for (package, item) in &self.packages {
            for component in pick(item).keys() {
                owners.entry(component).or_default().push(package);
            }
        }

        owners
            .into_iter()
            .map(|(component, providers)| {
                let mut qualified: Vec<String> = providers
                    .iter()
                    .map(|provider| format!("{provider}/{component}"))
                    .collect();
                qualified.sort();
                format!("{component} ({})", qualified.join(", "))
            })
            .collect()
    }

    /// 每行一个组件：`组件名（提供它的全限定名）`，多个提供者以顿号分隔。
    pub fn template_names(&self) -> Vec<String> {
        self.display_names(|package| &package.templates)
    }

    pub fn dumper_names(&self) -> Vec<String> {
        self.display_names(|package| &package.dumpers)
    }
}

/// 组件名解析失败的原因。
#[derive(Debug, thiserror::Error)]
pub(super) enum ResolveError {
    #[error("组件名 {name} 非法")]
    InvalidName { name: String },
    #[error("没有找到包 {package}")]
    PackageNotFound { package: String },
    #[error("包 {package} 没有组件 {component}")]
    ComponentNotFound { package: String, component: String },
    #[error("没有找到组件 {name}")]
    NotFound { name: String },
    #[error("组件 {name} 有歧义，可能的组件：{}；请指定其中一个", candidates.join("、"))]
    Ambiguous {
        name: String,
        candidates: Vec<String>,
    },
}

fn resolve_entry(dir: &Path, manifest: &PluginManifest) -> Result<Option<PathBuf>> {
    let Some(entry) = &manifest.entry else {
        return Ok(None);
    };
    let path =
        resolve_within(dir, entry).with_context(|| format!("entry {} 非法", entry.display()))?;
    if !path.is_file() {
        bail!("entry 不存在 {}", entry.display());
    }
    Ok(Some(path))
}

fn resolve_assets(dir: &Path, manifest: &PluginManifest) -> Result<Option<PathBuf>> {
    let Some(asset_dir) = &manifest.asset_dir else {
        return Ok(None);
    };
    let path = resolve_within(dir, asset_dir)
        .with_context(|| format!("asset_dir {} 非法", asset_dir.display()))?;
    if !path.is_dir() {
        bail!("asset_dir（{}）不可访问", asset_dir.display());
    }
    Ok(Some(path))
}

fn validate_template_dirs(dir: &Path, manifest: &PluginManifest) -> Result<()> {
    for component in &manifest.components {
        if let ComponentBody::RenTemplate(spec) = &component.body
            && let Some(template) = &spec.template
        {
            let path = resolve_within(dir, template)
                .with_context(|| format!("模板目录 {} 非法", template.display()))?;
            if !path.is_dir() {
                bail!("模板目录 {} 不存在", template.display());
            }
        }
    }
    Ok(())
}
