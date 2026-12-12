//! 原版 `Flag.odn`（65,920 字节）只读导入器。
//!
//! 实证结构（严格只读，绝不回写原版文件）：
//! - `[0 .. 65536)`：512 脚本 × 128 字节已读消息位图，全区 `XOR 0x90`；
//! - `[65536 .. 65920)`：128 组 × 3 字节 OmakeFlag 位图（bank 0..=2，每 bank 1,024 bit），
//!   第 `k` 组 3 字节均 `XOR ((0x52 + k) & 0xFF)`。

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use crate::error::{OdnError, OdnResult};
use crate::vfs::GameVfs;

/// 原版 `Flag.odn` 精确字节长度。
pub const ORIGINAL_FLAG_ODN_LEN: usize = 65_920;
/// 已读位图区大小（512 × 128 字节）。
pub const READ_BITMAP_LEN: usize = 65_536;
/// 已读位图区 XOR 密钥。
pub const READ_BITMAP_XOR: u8 = 0x90;
/// OmakeFlag 区域每 bank 字节数（128 × 8 = 1024 bits）。
pub const OMAKE_BANK_BYTES: usize = 128;
/// OmakeFlag 银行数（bank 0..=2）。
pub const OMAKE_BANK_COUNT: usize = 3;
/// OmakeFlag 区域递增 XOR 初始键。
pub const OMAKE_XOR_BASE: u8 = 0x52;

/// 从原版 `Flag.odn` 只读解码出的已读与解锁状态。
#[derive(Debug, Clone)]
pub struct OriginalFlagData {
    /// 已解码的 65,536 字节已读位图（512 脚本 × 128B）。
    pub read_bitmap: Vec<u8>,
    /// 3 个 OmakeFlag 银行的已解锁 flag 编号集合（范围 `0..1024`）。
    pub omake_banks: [BTreeSet<u16>; OMAKE_BANK_COUNT],
}

impl OriginalFlagData {
    /// 从原始 `Flag.odn` 字节流解码。
    pub fn from_bytes(raw: &[u8]) -> OdnResult<Self> {
        if raw.len() < ORIGINAL_FLAG_ODN_LEN {
            return Err(OdnError::SaveError(format!(
                "Flag.odn 长度不足: 期望至少 {} 字节，实际 {} 字节",
                ORIGINAL_FLAG_ODN_LEN,
                raw.len()
            )));
        }

        let mut read_bitmap = Vec::with_capacity(READ_BITMAP_LEN);
        for &b in &raw[..READ_BITMAP_LEN] {
            read_bitmap.push(b ^ READ_BITMAP_XOR);
        }

        let mut omake_banks: [BTreeSet<u16>; OMAKE_BANK_COUNT] =
            [BTreeSet::new(), BTreeSet::new(), BTreeSet::new()];

        for k in 0..OMAKE_BANK_BYTES {
            let key = OMAKE_XOR_BASE.wrapping_add(k as u8);
            for bank in 0..OMAKE_BANK_COUNT {
                let offset = READ_BITMAP_LEN + k * OMAKE_BANK_COUNT + bank;
                let decoded = raw[offset] ^ key;
                if decoded != 0 {
                    for bit in 0..8 {
                        if (decoded & (1u8 << bit)) != 0 {
                            let flag_id = (k * 8 + bit) as u16;
                            omake_banks[bank].insert(flag_id);
                        }
                    }
                }
            }
        }

        Ok(Self {
            read_bitmap,
            omake_banks,
        })
    }

    /// 从指定文件路径只读加载 `Flag.odn`。
    pub fn from_file(path: &Path) -> OdnResult<Self> {
        let raw = fs::read(path)?;
        Self::from_bytes(&raw)
    }

    /// 自动从 `GameVfs`（优先 `data/Flag.odn`，其次 `../存档/data/Flag.odn`）只读导入。
    pub fn load_optional_from_vfs(vfs: &GameVfs) -> OdnResult<Option<Self>> {
        match vfs.locate_original_flag_odn() {
            Some(path) => Ok(Some(Self::from_file(&path)?)),
            None => Ok(None),
        }
    }

    /// 检查某个 `OmakeFlag(bank, flag_id)` 是否已解锁。
    pub fn is_omake_unlocked(&self, bank: usize, flag_id: u16) -> bool {
        self.omake_banks
            .get(bank)
            .is_some_and(|set| set.contains(&flag_id))
    }

    /// 统计指定闭区间内（如 Gallery `30..=265` 或 Memory `800..=833`）已解锁数量。
    pub fn count_unlocked_in_range(&self, bank: usize, start: u16, end_inclusive: u16) -> usize {
        self.omake_banks
            .get(bank)
            .map(|set| set.range(start..=end_inclusive).count())
            .unwrap_or(0)
    }

    /// 查询某脚本某句消息是否已读。
    pub fn is_message_read(&self, script_id: usize, msg_index: usize) -> bool {
        if script_id >= 512 || msg_index >= 1024 {
            return false;
        }
        let byte_idx = script_id * 128 + (msg_index / 8);
        let bit = msg_index % 8;
        self.read_bitmap
            .get(byte_idx)
            .is_some_and(|&b| (b & (1u8 << bit)) != 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flag_odn_roundtrip_synthetic() {
        let mut raw = vec![READ_BITMAP_XOR; ORIGINAL_FLAG_ODN_LEN];
        // 清零 Omake 区：填上各组对应的 XOR 键
        for k in 0..OMAKE_BANK_BYTES {
            let key = OMAKE_XOR_BASE.wrapping_add(k as u8);
            for bank in 0..OMAKE_BANK_COUNT {
                raw[READ_BITMAP_LEN + k * OMAKE_BANK_COUNT + bank] = key;
            }
        }
        // 标记 script 10 msg 5 已读
        raw[10 * 128] = (1u8 << 5) ^ READ_BITMAP_XOR;
        // 标记 bank 0 flag 30 和 bank 0 flag 800 已解锁
        let k30 = 30 / 8;
        raw[READ_BITMAP_LEN + k30 * 3] = (1u8 << (30 % 8)) ^ OMAKE_XOR_BASE.wrapping_add(k30 as u8);
        let k800 = 800 / 8;
        raw[READ_BITMAP_LEN + k800 * 3] =
            (1u8 << (800 % 8)) ^ OMAKE_XOR_BASE.wrapping_add(k800 as u8);

        let parsed = OriginalFlagData::from_bytes(&raw).unwrap();
        assert!(parsed.is_message_read(10, 5));
        assert!(!parsed.is_message_read(10, 6));
        assert!(parsed.is_omake_unlocked(0, 30));
        assert!(parsed.is_omake_unlocked(0, 800));
        assert!(!parsed.is_omake_unlocked(0, 31));
    }
}
