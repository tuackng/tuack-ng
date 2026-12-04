//! 由登记项构造渲染器、处理器与导出器。

use tempfile::TempDir;

use tuack_lib::dump::Dumper;
use tuack_lib::ren::{RenProcessor, Renderer};

use super::registry::Component;
use crate::dump::{DumperFactory, plugin::PluginDumper};
use crate::prelude::*;
use crate::ren::processors::{ProcessorFactory, plugin::PluginProcessor};
use crate::ren::{RendererFactory, plugin::PluginRenderer};

impl Component<RendererFactory> {
    pub fn build(&self, tmp: Arc<TempDir>) -> Result<Box<dyn Renderer>> {
        match self {
            Self::Native(build) => build(tmp),
            Self::Wasm(wasm) => Ok(Box::new(PluginRenderer::new(wasm, tmp)?)),
        }
    }
}

impl Component<ProcessorFactory> {
    pub fn build(&self) -> Result<Box<dyn RenProcessor>> {
        match self {
            Self::Native(build) => Ok(build()),
            Self::Wasm(wasm) => Ok(Box::new(PluginProcessor::new(wasm)?)),
        }
    }
}

impl Component<DumperFactory> {
    pub fn build(&self, tmp: Arc<TempDir>, assets_dirs: &[PathBuf]) -> Result<Box<dyn Dumper>> {
        match self {
            Self::Native(build) => build(tmp, assets_dirs),
            Self::Wasm(wasm) => Ok(Box::new(PluginDumper::new(wasm, tmp)?)),
        }
    }
}
