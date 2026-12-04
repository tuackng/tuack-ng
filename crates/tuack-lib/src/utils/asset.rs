use crate::data::Reader;
use crate::prelude::*;

/// 资源引用：由宿主分配、对使用方不透明的资源标识。
///
/// 数值本身没有含义，离开产生它的资源目录就不再指向任何东西。
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Asset(u64);

impl Asset {
    /// 底层数值，仅供跨边界编解码使用。
    pub const fn raw(self) -> u64 {
        self.0
    }
}

impl From<u64> for Asset {
    fn from(raw: u64) -> Self {
        Asset(raw)
    }
}

/// 资源提供方：按 [`Asset`] 惰性返回资源字节流。
///
/// 具体的资源来源（如文件系统）不暴露在接口上。
pub trait AssetProvider: Send + Sync {
    /// 打开 `asset` 代表的资源。每次返回从头读取、游标独立的流。
    ///
    /// # Errors
    ///
    /// 资源未登记或打不开时返回 `Err`。
    fn load(&self, asset: Asset) -> Result<Box<dyn Reader>>;

    /// 由提供方把 `asset` 代表的资源整份复制到 `dest`，字节不经过调用方。
    ///
    /// `dest` 是调用方可见的路径：原生实现解释为宿主机路径，插件实现解释为 WASI 路径。
    ///
    /// # Errors
    ///
    /// 资源未登记、`dest` 不可写或复制失败时返回 `Err`。
    fn copy_to(&self, asset: Asset, dest: &Path) -> Result<()>;
}
