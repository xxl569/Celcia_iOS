//! VALKYRIA ODN 音频读取器与 `<= 16 MiB` SE 缓存。
//!
//! 全部音频（`data04.odn` 126 SE、`data05.odn` 19 BGM、`snd/data00~05.odn` 3,540 Voice）
//! 均为明文标准 Ogg Vorbis 字节流：
//! - SE 使用 `<= 16 MiB` 严格 LRU 缓冲；
//! - Voice 单次播放直接零拷贝读出，播完即释放，绝不长驻 LRU。

use crate::error::{OdnError, OdnResult};
use crate::lru::{ByteLruCache, ByteSized, SE_LRU_MAX_BYTES};
use crate::vfs::GameVfs;

/// 校验字节流是否以标准 Ogg 容器魔数 `OggS` 开头。
#[inline]
pub fn is_valid_ogg(bytes: &[u8]) -> bool {
    bytes.len() >= 4 && &bytes[0..4] == b"OggS"
}

/// 缓存用 Ogg 字节包包装。
#[derive(Debug, Clone)]
pub struct OggBlob {
    pub bytes: Vec<u8>,
}

impl ByteSized for OggBlob {
    #[inline]
    fn byte_size(&self) -> usize {
        self.bytes.len()
    }
}

/// SE 音效 `<= 16 MiB` LRU 缓存。
pub struct SeAudioCache {
    lru: ByteLruCache<u32, OggBlob>,
}

impl Default for SeAudioCache {
    fn default() -> Self {
        Self::new(SE_LRU_MAX_BYTES)
    }
}

impl SeAudioCache {
    /// 创建 SE 缓存（硬上限钳制在 `16 MiB` 以内）。
    pub fn new(max_bytes: usize) -> Self {
        Self {
            lru: ByteLruCache::new(max_bytes.min(SE_LRU_MAX_BYTES)),
        }
    }

    /// 当前占用字节数。
    #[inline]
    pub fn current_bytes(&self) -> usize {
        self.lru.current_bytes()
    }

    /// 读取并缓存指定 SE 索引对应的 Ogg Vorbis 字节切片。
    pub fn get_or_load_se(&mut self, vfs: &GameVfs, se_id: usize) -> OdnResult<&[u8]> {
        let key = se_id as u32;
        if self.lru.peek(&key).is_some() {
            return Ok(&self.lru.get(&key).expect("peek succeeded").bytes);
        }
        let raw = vfs.se_pack.get_bytes_by_index(se_id)?;
        if !is_valid_ogg(raw) {
            return Err(OdnError::AudioInvalid {
                entry: format!("data04:#{}", se_id),
                detail: "缺少 OggS 魔数头".to_string(),
            });
        }
        self.lru.insert(key, OggBlob { bytes: raw.to_vec() });
        Ok(&self
            .lru
            .get(&key)
            .ok_or_else(|| OdnError::AudioInvalid {
                entry: format!("data04:#{}", se_id),
                detail: "单条 SE 超出 16 MiB 缓存上限".to_string(),
            })?
            .bytes)
    }

    /// 清空 SE 缓存。
    pub fn clear(&mut self) {
        self.lru.clear();
    }
}

/// 读取指定 BGM（`data05.odn`）的零拷贝 Ogg 切片并校验 `OggS` 头。
pub fn read_bgm_ogg(vfs: &GameVfs, bgm_id: usize) -> OdnResult<&[u8]> {
    let raw = vfs.bgm_pack.get_bytes_by_index(bgm_id)?;
    if !is_valid_ogg(raw) {
        return Err(OdnError::AudioInvalid {
            entry: format!("data05:#{}", bgm_id),
            detail: "缺少 OggS 魔数头".to_string(),
        });
    }
    Ok(raw)
}

/// 读取指定 Voice（`snd/data00~05.odn`）的零拷贝 Ogg 切片并校验 `OggS` 头。
pub fn read_voice_ogg(vfs: &GameVfs, bank: usize, voice_id: usize) -> OdnResult<&[u8]> {
    let raw = vfs.get_voice_ogg(bank, voice_id)?;
    if !is_valid_ogg(raw) {
        return Err(OdnError::AudioInvalid {
            entry: format!("snd/data{:02}:#{}", bank, voice_id),
            detail: "缺少 OggS 魔数头".to_string(),
        });
    }
    Ok(raw)
}

/// 读取循环环境人声（BGCV）的零拷贝 Ogg 切片并校验 `OggS` 头。
pub fn read_bgcv_ogg<'a>(
    vfs: &'a GameVfs,
    pack_path: &str,
    voice_id: usize,
) -> OdnResult<&'a [u8]> {
    let raw = vfs.get_bgcv_ogg(pack_path, voice_id)?;
    if !is_valid_ogg(raw) {
        return Err(OdnError::AudioInvalid {
            entry: format!("{}:#{}", pack_path, voice_id),
            detail: "缺少 OggS 魔数头".to_string(),
        });
    }
    Ok(raw)
}
