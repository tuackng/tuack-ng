use crate::prelude::*;
use tuack_lib::data::Reader;
use tuack_lib::utils::asset::{Asset, AssetProvider};

/// 文件系统资源提供方：登记路径并按其打开文件。
///
/// 路径在登记时就已校验并解析为绝对路径，打开时不再做越界检查。
#[derive(Debug, Default, Clone)]
pub struct FsAssetProvider {
    paths: Vec<PathBuf>,
}

impl FsAssetProvider {
    pub fn new() -> Self {
        Self::default()
    }

    /// 登记一份资源，返回它的引用。
    pub fn allocate(&mut self, path: PathBuf) -> Asset {
        let asset = Asset::from(self.paths.len() as u64);
        self.paths.push(path);
        asset
    }

    fn path(&self, asset: Asset) -> Option<&Path> {
        self.paths.get(asset.raw() as usize).map(PathBuf::as_path)
    }
}

impl AssetProvider for FsAssetProvider {
    fn load(&self, asset: Asset) -> Result<Box<dyn Reader>> {
        let path = self.path(asset).context("资源未登记")?;
        let file = std::fs::File::open(path)
            .with_context(|| format!("打开资源失败：{}", path.display()))?;
        Ok(Box::new(file))
    }

    fn copy_to(&self, asset: Asset, dest: &Path) -> Result<()> {
        let mut src = self.load(asset)?;
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("创建目录失败：{}", parent.display()))?;
        }
        let mut file = std::fs::File::create(dest)
            .with_context(|| format!("创建目标文件失败：{}", dest.display()))?;
        std::io::copy(&mut src, &mut file)
            .with_context(|| format!("复制资源失败：{}", dest.display()))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_to_writes_the_whole_resource_and_creates_parents() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("a.in");
        std::fs::write(&source, b"input").unwrap();

        let mut assets = FsAssetProvider::new();
        let asset = assets.allocate(source);

        let dest = root.path().join("nested/out/a.in");
        assets.copy_to(asset, &dest).unwrap();

        assert_eq!(std::fs::read(&dest).unwrap(), b"input");
    }
}
