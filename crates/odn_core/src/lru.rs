//! 严格字节级 LRU 缓存（守卫 iPhone 8 Plus 3GB RAM Jetsam 红线）。
//!
//! 蓝图硬性预算：
//! - Rust 图像 LRU 常规上限：`48 MiB` (`IMAGE_LRU_MAX_BYTES`)
//! - 后台/内存告警压缩上限：`16 MiB` (`IMAGE_LRU_BACKGROUND_BYTES`)
//! - SE 音频缓冲上限：`16 MiB` (`SE_LRU_MAX_BYTES`)

use std::collections::{HashMap, VecDeque};
use std::hash::Hash;

/// Rust 图像 LRU 默认上限（48 MiB）。
pub const IMAGE_LRU_MAX_BYTES: usize = 48 * 1024 * 1024;
/// 收到系统挂起或低内存警告时的压降上限（16 MiB）。
pub const IMAGE_LRU_BACKGROUND_BYTES: usize = 16 * 1024 * 1024;
/// SE 音效缓存硬上限（16 MiB）。
pub const SE_LRU_MAX_BYTES: usize = 16 * 1024 * 1024;

/// 可计量字节占用的缓存对象。
pub trait ByteSized {
    /// 返回对象占用的精确内存字节数。
    fn byte_size(&self) -> usize;
}

struct CacheEntry<V> {
    value: V,
    bytes: usize,
    generation: u64,
}

/// 严格按字节预算淘汰的确定性 LRU 缓存。
pub struct ByteLruCache<K, V> {
    max_bytes: usize,
    current_bytes: usize,
    tick: u64,
    map: HashMap<K, CacheEntry<V>>,
    order: VecDeque<(K, u64)>,
    hits: u64,
    misses: u64,
    evictions: u64,
}

impl<K, V> ByteLruCache<K, V>
where
    K: Eq + Hash + Clone,
    V: ByteSized,
{
    /// 创建指定字节上限的 LRU 缓存。
    pub fn new(max_bytes: usize) -> Self {
        Self {
            max_bytes,
            current_bytes: 0,
            tick: 0,
            map: HashMap::new(),
            order: VecDeque::new(),
            hits: 0,
            misses: 0,
            evictions: 0,
        }
    }

    /// 缓存上限字节数。
    #[inline]
    pub fn max_bytes(&self) -> usize {
        self.max_bytes
    }

    /// 当前总占用字节数（恒满足 `<= max_bytes()`）。
    #[inline]
    pub fn current_bytes(&self) -> usize {
        self.current_bytes
    }

    /// 当前条目数。
    #[inline]
    pub fn len(&self) -> usize {
        self.map.len()
    }

    /// 是否为空。
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    /// 统计信息：(命中次数, 未命中次数, 驱逐次数)。
    #[inline]
    pub fn stats(&self) -> (u64, u64, u64) {
        (self.hits, self.misses, self.evictions)
    }

    /// 动态调整最大预算，若当前占用超出新预算则立即按 LRU 顺序驱逐。
    pub fn set_max_bytes(&mut self, new_max_bytes: usize) -> usize {
        self.max_bytes = new_max_bytes;
        self.trim_to_bytes(new_max_bytes)
    }

    /// 查询条目并刷新其 LRU 热度。
    pub fn get(&mut self, key: &K) -> Option<&V> {
        if let Some(entry) = self.map.get_mut(key) {
            self.tick = self.tick.wrapping_add(1);
            entry.generation = self.tick;
            self.order.push_back((key.clone(), self.tick));
            self.hits += 1;
            self.compact_order_if_needed();
            self.map.get(key).map(|e| &e.value)
        } else {
            self.misses += 1;
            None
        }
    }

    /// 只读查看条目，不改变 LRU 顺序。
    pub fn peek(&self, key: &K) -> Option<&V> {
        self.map.get(key).map(|e| &e.value)
    }

    /// 插入或覆盖条目，并严格驱逐最久未用项直至不超预算。
    pub fn insert(&mut self, key: K, value: V) -> bool {
        let bytes = value.byte_size();
        if bytes > self.max_bytes {
            self.remove(&key);
            return false;
        }
        if let Some(old) = self.map.remove(&key) {
            self.current_bytes = self.current_bytes.saturating_sub(old.bytes);
        }
        while self.current_bytes + bytes > self.max_bytes {
            if !self.evict_one() {
                break;
            }
        }
        self.tick = self.tick.wrapping_add(1);
        let gen_id = self.tick;
        self.map.insert(
            key.clone(),
            CacheEntry {
                value,
                bytes,
                generation: gen_id,
            },
        );
        self.order.push_back((key, gen_id));
        self.current_bytes += bytes;
        self.compact_order_if_needed();
        true
    }

    /// 移除指定键。
    pub fn remove(&mut self, key: &K) -> Option<V> {
        if let Some(old) = self.map.remove(key) {
            self.current_bytes = self.current_bytes.saturating_sub(old.bytes);
            Some(old.value)
        } else {
            None
        }
    }

    /// 清空全部缓存。
    pub fn clear(&mut self) {
        self.map.clear();
        self.order.clear();
        self.current_bytes = 0;
    }

    /// 将当前占用压降至不超过 `target_bytes`（用于后台挂起与低内存告警）。
    pub fn trim_to_bytes(&mut self, target_bytes: usize) -> usize {
        let limit = target_bytes.min(self.max_bytes);
        while self.current_bytes > limit {
            if !self.evict_one() {
                break;
            }
        }
        self.current_bytes
    }

    fn evict_one(&mut self) -> bool {
        while let Some((key, gen_id)) = self.order.pop_front() {
            let is_live = self
                .map
                .get(&key)
                .is_some_and(|entry| entry.generation == gen_id);
            if is_live {
                if let Some(removed) = self.map.remove(&key) {
                    self.current_bytes = self.current_bytes.saturating_sub(removed.bytes);
                    self.evictions += 1;
                    return true;
                }
            }
        }
        false
    }

    fn compact_order_if_needed(&mut self) {
        let limit = self.map.len().saturating_mul(4).max(64);
        if self.order.len() <= limit {
            return;
        }
        let mut compacted = VecDeque::with_capacity(self.map.len());
        while let Some((key, gen_id)) = self.order.pop_front() {
            if self
                .map
                .get(&key)
                .is_some_and(|entry| entry.generation == gen_id)
            {
                compacted.push_back((key, gen_id));
            }
        }
        self.order = compacted;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct DummyBlob(usize);
    impl ByteSized for DummyBlob {
        fn byte_size(&self) -> usize {
            self.0
        }
    }

    #[test]
    fn lru_enforces_48mb_and_16mb_background_trim() {
        let mut cache = ByteLruCache::new(IMAGE_LRU_MAX_BYTES);
        // 模拟 1024x768 RGBA8 (3 MiB) 逐帧插入 24 张 = 72 MiB，必须恒 <= 48 MiB
        let frame_bytes = 1024 * 768 * 4;
        for i in 0..24u32 {
            assert!(cache.insert(i, DummyBlob(frame_bytes)));
            assert!(cache.current_bytes() <= IMAGE_LRU_MAX_BYTES);
        }
        assert_eq!(cache.len(), 16);
        assert_eq!(cache.current_bytes(), IMAGE_LRU_MAX_BYTES);

        // 后台压降至 <= 16 MiB
        let after = cache.trim_to_bytes(IMAGE_LRU_BACKGROUND_BYTES);
        assert!(after <= IMAGE_LRU_BACKGROUND_BYTES);
        assert_eq!(cache.len(), 5); // 5 * 3 MiB = 15 MiB <= 16 MiB
    }
}
