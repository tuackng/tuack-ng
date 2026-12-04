//! 插件调用期间的资产流句柄表。

use std::collections::HashMap;
use std::io::Read;
use std::sync::Mutex;

use tuack_lib::data::Reader;
use tuack_lib::plugin::AssetError;

/// 本次调用内打开的资产流句柄表：只负责分配句柄、读取与失效。
///
/// `Mutex` 只为让持有者满足 `Send + Sync`，不跨调用共享。
pub(super) struct StreamTable {
    streams: Mutex<HashMap<u64, Box<dyn Reader>>>,
    next_id: u64,
}

impl StreamTable {
    pub(super) fn new() -> Self {
        Self {
            streams: Mutex::new(HashMap::new()),
            next_id: 0,
        }
    }

    /// 登记一条流，返回它的句柄。
    pub(super) fn insert(&mut self, stream: Box<dyn Reader>) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        self.streams
            .get_mut()
            .expect("资产流表 poisoned")
            .insert(id, stream);
        id
    }

    /// 读取一段，读到 EOF 返回空。`len` 由插件传入，钳到上限避免超量分配。
    pub(super) fn read(&mut self, id: u64, len: u64) -> Result<Vec<u8>, AssetError> {
        const MAX_ASSET_CHUNK: u64 = 1024 * 1024;
        let len = len.min(MAX_ASSET_CHUNK);
        let stream = self
            .streams
            .get_mut()
            .expect("资产流表 poisoned")
            .get_mut(&id)
            .ok_or(AssetError::InvalidHandle(id))?;
        let mut buf = vec![0u8; len as usize];
        let n = stream
            .read(&mut buf)
            .map_err(|e| AssetError::Io(e.to_string()))?;
        buf.truncate(n);
        Ok(buf)
    }

    pub(super) fn close(&mut self, id: u64) {
        self.streams
            .get_mut()
            .expect("资产流表 poisoned")
            .remove(&id);
    }
}
