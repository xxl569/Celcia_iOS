//! 大小写无关只读虚拟文件系统（VFS）与 VALKYRIA ODN 封包解析器。
//!
//! 严格遵守只读红线：严禁对原版游戏目录执行任何写入、修改或重命名操作。
//! 适配 iOS APFS 大小写敏感文件系统：初始化时递归扫描资产目录，将所有相对路径折叠为
//! 小写正斜杠键（如 `data00.odn`、`snd/data01.odn`、`data/flag.odn`、`uif_config.json`）。

use std::collections::HashMap;
use std::fs::{self, File};
use std::path::{Path, PathBuf};

use memmap2::Mmap;

use crate::error::{OdnError, OdnResult};

/// 归一化相对资产路径（小写 + 正斜杠 + 去除首尾空白与 `./`）。
pub fn normalize_rel_path(path: &str) -> String {
    let mut s = path.trim().replace('\\', "/");
    while let Some(rest) = s.strip_prefix("./") {
        s = rest.to_string();
    }
    while let Some(rest) = s.strip_prefix('/') {
        s = rest.to_string();
    }
    s.to_ascii_lowercase()
}

/// 递减异或解密（用于 `data02.odn`、`data03.odn`、`data06.odn`）。
///
/// 公式：`plain[i] = raw[i] ^ ((0xFF - (i & 0xFF)) & 0xFF)`。
pub fn decrypt_xor_descending(raw: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(raw.len());
    for (i, &b) in raw.iter().enumerate() {
        let key = (0xFFu16 - ((i & 0xFF) as u16)) as u8;
        out.push(b ^ key);
    }
    out
}

/// 16 字节或 24 字节封包内的单个条目元数据。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OdnEntry {
    /// 8 字节 ASCII 条目名（已去尾空格与 NUL，保持原始大小写）。
    pub name: String,
    /// 在封包文件（或已解密缓冲）中的起始字节偏移。
    pub offset: usize,
    /// 条目有效载荷字节长度。
    pub size: usize,
    /// 24B 音频索引附带的原始 PCM/辅助长度字段（16B 封包固定为 0）。
    pub aux_len: u32,
}

/// 16B 明文图像封包（`data00.odn` / `data01.odn` / `data07.odn` / `data08.odn`），基于 `Mmap` 零拷贝读取。
pub struct MappedOdn16 {
    archive_name: String,
    mmap: Mmap,
    entries: Vec<OdnEntry>,
    by_name: HashMap<String, usize>,
}

impl MappedOdn16 {
    /// 打开并解析 16B 索引明文封包。
    ///
    /// 自动识别两类布局：
    /// - 带 `END_` 哨兵的相对偏移封包（`data00.odn`、`data07.odn`）；
    /// - 无 `END_` 哨兵的绝对偏移封包（`data01.odn`、`data08.odn`）。
    pub fn open(archive_name: impl Into<String>, path: &Path) -> OdnResult<Self> {
        let archive_name = archive_name.into();
        let file = File::open(path)?;
        let mmap = unsafe { Mmap::map(&file)? };
        let bytes: &[u8] = &mmap;
        let file_len = bytes.len();

        let mut raw_entries: Vec<(String, usize)> = Vec::new();
        let mut pos = 0usize;
        let mut base = 0usize;
        let mut first_off: Option<usize> = None;

        while pos + 16 <= file_len {
            let rec = &bytes[pos..pos + 16];
            if rec.starts_with(b"END_") || rec.starts_with(b"ffffffff") {
                base = pos + 16;
                break;
            }
            let name_raw = std::str::from_utf8(&rec[0..8]).map_err(|_| OdnError::InvalidArchive {
                archive: archive_name.clone(),
                detail: format!("偏移 0x{:X} 处条目名非 ASCII", pos),
            })?;
            let off_raw = std::str::from_utf8(&rec[8..16]).map_err(|_| OdnError::InvalidArchive {
                archive: archive_name.clone(),
                detail: format!("偏移 0x{:X} 处偏移量非 ASCII", pos),
            })?;
            let off = usize::from_str_radix(off_raw.trim(), 16).map_err(|_| {
                OdnError::InvalidArchive {
                    archive: archive_name.clone(),
                    detail: format!("偏移 0x{:X} 处十六进制解析失败: {:?}", pos, off_raw),
                }
            })?;

            if first_off.is_none() {
                first_off = Some(off);
            }
            raw_entries.push((name_raw.trim_end_matches(['\0', ' ']).to_string(), off));
            pos += 16;

            // 若首条偏移 > 0（绝对偏移布局），读取到首个载荷起点即停止索引扫描
            if let Some(fo) = first_off {
                if fo > 0 && pos >= fo {
                    base = 0;
                    break;
                }
            }
        }

        if raw_entries.is_empty() {
            return Err(OdnError::InvalidArchive {
                archive: archive_name,
                detail: "索引条目为空".to_string(),
            });
        }

        let mut entries = Vec::with_capacity(raw_entries.len());
        let mut by_name = HashMap::with_capacity(raw_entries.len());
        for i in 0..raw_entries.len() {
            let (ref name, off) = raw_entries[i];
            let start = base.checked_add(off).ok_or_else(|| OdnError::InvalidArchive {
                archive: archive_name.clone(),
                detail: "条目偏移溢出".to_string(),
            })?;
            let end = if i + 1 < raw_entries.len() {
                base.checked_add(raw_entries[i + 1].1)
                    .ok_or_else(|| OdnError::InvalidArchive {
                        archive: archive_name.clone(),
                        detail: "下一条目偏移溢出".to_string(),
                    })?
            } else {
                file_len
            };
            if start > end || end > file_len {
                return Err(OdnError::InvalidArchive {
                    archive: archive_name.clone(),
                    detail: format!(
                        "条目 {} 区间 [0x{:X}..0x{:X}) 越界 (file_len=0x{:X})",
                        name, start, end, file_len
                    ),
                });
            }
            by_name.insert(name.to_ascii_lowercase(), i);
            entries.push(OdnEntry {
                name: name.clone(),
                offset: start,
                size: end - start,
                aux_len: 0,
            });
        }

        Ok(Self {
            archive_name,
            mmap,
            entries,
            by_name,
        })
    }

    /// 后台/低内存告警时向内核归还 mmap 只读物理页（Unix/iOS 生效，Windows 安全空操作）。
    #[inline]
    pub fn advise_dontneed(&self) {
        #[cfg(unix)]
        {
            // SAFETY: 仅在低内存/后台回调的独占同步时机调用，无活跃的 mmap 切片借用，且映射为只读文件页。
            unsafe {
                let _ = self.mmap.unchecked_advise(memmap2::UncheckedAdvice::DontNeed);
            }
        }
    }

    /// 封包名称。
    #[inline]
    pub fn archive_name(&self) -> &str {
        &self.archive_name
    }

    /// 全部条目元数据。
    #[inline]
    pub fn entries(&self) -> &[OdnEntry] {
        &self.entries
    }

    /// 条目总数。
    #[inline]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// 是否为空。
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// 按下标零拷贝读取条目载荷。
    pub fn get_bytes_by_index(&self, index: usize) -> OdnResult<&[u8]> {
        let entry = self.entries.get(index).ok_or_else(|| OdnError::EntryNotFound {
            archive: self.archive_name.clone(),
            entry: format!("#{}", index),
        })?;
        Ok(&self.mmap[entry.offset..entry.offset + entry.size])
    }

    /// 按名称（大小写无关）零拷贝读取条目载荷。
    pub fn get_bytes_by_name(&self, name: &str) -> OdnResult<&[u8]> {
        let idx = self
            .by_name
            .get(&name.to_ascii_lowercase())
            .copied()
            .ok_or_else(|| OdnError::EntryNotFound {
                archive: self.archive_name.clone(),
                entry: name.to_string(),
            })?;
        self.get_bytes_by_index(idx)
    }
}

/// 16B 递减 XOR 加密文本封包（`data02.odn` / `data03.odn` / `data06.odn`）。
///
/// 整包大小仅 162 KB ~ 1.88 MB，一次性解密驻留内存后零拷贝切片。
pub struct DecryptedOdn16 {
    archive_name: String,
    plain: Vec<u8>,
    entries: Vec<OdnEntry>,
    by_name: HashMap<String, usize>,
}

impl DecryptedOdn16 {
    /// 打开并解密 16B 递减 XOR 封包。
    pub fn open(archive_name: impl Into<String>, path: &Path) -> OdnResult<Self> {
        let raw = fs::read(path)?;
        Self::from_encrypted_bytes(archive_name, &raw)
    }

    /// 从内存密文字节解密并解析 16B 索引。
    pub fn from_encrypted_bytes(archive_name: impl Into<String>, raw: &[u8]) -> OdnResult<Self> {
        let archive_name = archive_name.into();
        let plain = decrypt_xor_descending(raw);
        let total_len = plain.len();

        let mut raw_entries: Vec<(String, usize)> = Vec::new();
        let mut pos = 0usize;
        let mut found_sentinel = false;

        while pos + 16 <= total_len {
            let rec = &plain[pos..pos + 16];
            let name_raw = std::str::from_utf8(&rec[0..8]).map_err(|_| OdnError::InvalidArchive {
                archive: archive_name.clone(),
                detail: format!("解密后偏移 0x{:X} 处条目名非 ASCII", pos),
            })?;
            if name_raw == "ffffffff" {
                pos += 16;
                found_sentinel = true;
                break;
            }
            let off_raw = std::str::from_utf8(&rec[8..16]).map_err(|_| OdnError::InvalidArchive {
                archive: archive_name.clone(),
                detail: format!("解密后偏移 0x{:X} 处偏移量非 ASCII", pos),
            })?;
            let off = usize::from_str_radix(off_raw.trim(), 16).map_err(|_| {
                OdnError::InvalidArchive {
                    archive: archive_name.clone(),
                    detail: format!("解密后偏移 0x{:X} 处十六进制异常: {:?}", pos, off_raw),
                }
            })?;
            raw_entries.push((name_raw.trim_end_matches(['\0', ' ']).to_string(), off));
            pos += 16;
        }

        if !found_sentinel || raw_entries.is_empty() {
            return Err(OdnError::InvalidArchive {
                archive: archive_name,
                detail: "未找到 ffffffff 哨兵或索引为空".to_string(),
            });
        }

        let base = pos;
        let mut entries = Vec::with_capacity(raw_entries.len());
        let mut by_name = HashMap::with_capacity(raw_entries.len());
        for i in 0..raw_entries.len() {
            let (ref name, off) = raw_entries[i];
            let start = base + off;
            let end = if i + 1 < raw_entries.len() {
                base + raw_entries[i + 1].1
            } else {
                total_len
            };
            if start > end || end > total_len {
                return Err(OdnError::InvalidArchive {
                    archive: archive_name.clone(),
                    detail: format!(
                        "加密条目 {} 区间 [0x{:X}..0x{:X}) 越界 (len=0x{:X})",
                        name, start, end, total_len
                    ),
                });
            }
            by_name.insert(name.to_ascii_lowercase(), i);
            entries.push(OdnEntry {
                name: name.clone(),
                offset: start,
                size: end - start,
                aux_len: 0,
            });
        }

        Ok(Self {
            archive_name,
            plain,
            entries,
            by_name,
        })
    }

    /// 条目列表。
    #[inline]
    pub fn entries(&self) -> &[OdnEntry] {
        &self.entries
    }

    /// 条目数。
    #[inline]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// 是否为空。
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// 按下标获取已解密字节切片。
    pub fn get_bytes_by_index(&self, index: usize) -> OdnResult<&[u8]> {
        let entry = self.entries.get(index).ok_or_else(|| OdnError::EntryNotFound {
            archive: self.archive_name.clone(),
            entry: format!("#{}", index),
        })?;
        Ok(&self.plain[entry.offset..entry.offset + entry.size])
    }

    /// 按名称（大小写无关）获取已解密字节切片。
    pub fn get_bytes_by_name(&self, name: &str) -> OdnResult<&[u8]> {
        let idx = self
            .by_name
            .get(&name.to_ascii_lowercase())
            .copied()
            .ok_or_else(|| OdnError::EntryNotFound {
                archive: self.archive_name.clone(),
                entry: name.to_string(),
            })?;
        self.get_bytes_by_index(idx)
    }
}

/// 24B 索引音频封包（`data04.odn` / `data05.odn` / `snd/data00~05.odn`），基于 `Mmap` 零拷贝读取。
pub struct MappedOdn24 {
    archive_name: String,
    mmap: Mmap,
    entries: Vec<OdnEntry>,
    by_name: HashMap<String, usize>,
}

impl MappedOdn24 {
    /// 打开并解析 24B 索引明文 Ogg 封包。
    ///
    /// 索引最后一条为哨兵（其偏移等于文件总字节数），有效音频数为 `recs - 1`。
    pub fn open(archive_name: impl Into<String>, path: &Path) -> OdnResult<Self> {
        let archive_name = archive_name.into();
        let file = File::open(path)?;
        let mmap = unsafe { Mmap::map(&file)? };
        let bytes: &[u8] = &mmap;
        let file_len = bytes.len();

        let mut recs: Vec<(String, usize, u32)> = Vec::new();
        let mut pos = 0usize;
        let mut first_off: Option<usize> = None;

        while pos + 24 <= file_len {
            let rec = &bytes[pos..pos + 24];
            let name_raw = std::str::from_utf8(&rec[0..8]).map_err(|_| OdnError::InvalidArchive {
                archive: archive_name.clone(),
                detail: format!("24B 索引偏移 0x{:X} 处名称非 ASCII", pos),
            })?;
            let off_raw = std::str::from_utf8(&rec[8..16]).map_err(|_| OdnError::InvalidArchive {
                archive: archive_name.clone(),
                detail: format!("24B 索引偏移 0x{:X} 处偏移非 ASCII", pos),
            })?;
            let aux_raw =
                std::str::from_utf8(&rec[16..24]).map_err(|_| OdnError::InvalidArchive {
                    archive: archive_name.clone(),
                    detail: format!("24B 索引偏移 0x{:X} 处辅助长度非 ASCII", pos),
                })?;

            let off = usize::from_str_radix(off_raw.trim(), 16).map_err(|_| {
                OdnError::InvalidArchive {
                    archive: archive_name.clone(),
                    detail: format!("24B 索引偏移解析失败: {:?}", off_raw),
                }
            })?;
            let aux = u32::from_str_radix(aux_raw.trim(), 16).unwrap_or(0);

            if first_off.is_none() {
                first_off = Some(off);
            }
            recs.push((name_raw.trim_end_matches(['\0', ' ']).to_string(), off, aux));
            pos += 24;

            if let Some(fo) = first_off {
                if fo > 0 && pos >= fo {
                    break;
                }
            }
        }

        if recs.len() < 2 {
            return Err(OdnError::InvalidArchive {
                archive: archive_name,
                detail: "24B 音频索引记录不足".to_string(),
            });
        }

        // 最后一条若指向文件尾（哨兵），则有效条目为 recs[0..recs.len()-1]
        let valid_count = if recs.last().is_some_and(|r| r.1 >= file_len) {
            recs.len() - 1
        } else {
            recs.len()
        };

        let mut entries = Vec::with_capacity(valid_count);
        let mut by_name = HashMap::with_capacity(valid_count);
        for i in 0..valid_count {
            let (ref name, start, aux_len) = recs[i];
            let end = if i + 1 < recs.len() {
                recs[i + 1].1.min(file_len)
            } else {
                file_len
            };
            if start > end || end > file_len {
                return Err(OdnError::InvalidArchive {
                    archive: archive_name.clone(),
                    detail: format!(
                        "音频条目 {} 区间 [0x{:X}..0x{:X}) 越界 (file_len=0x{:X})",
                        name, start, end, file_len
                    ),
                });
            }
            by_name.insert(name.to_ascii_lowercase(), i);
            entries.push(OdnEntry {
                name: name.clone(),
                offset: start,
                size: end - start,
                aux_len,
            });
        }

        Ok(Self {
            archive_name,
            mmap,
            entries,
            by_name,
        })
    }

    /// 后台/低内存告警时向内核归还 mmap 只读物理页（Unix/iOS 生效，Windows 安全空操作）。
    #[inline]
    pub fn advise_dontneed(&self) {
        #[cfg(unix)]
        {
            // SAFETY: 仅在低内存/后台回调的独占同步时机调用，无活跃的 mmap 切片借用，且映射为只读文件页。
            unsafe {
                let _ = self.mmap.unchecked_advise(memmap2::UncheckedAdvice::DontNeed);
            }
        }
    }

    /// 条目元数据。
    #[inline]
    pub fn entries(&self) -> &[OdnEntry] {
        &self.entries
    }

    /// 有效音频条目数。
    #[inline]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// 是否为空。
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// 按索引零拷贝返回 Ogg 字节切片。
    pub fn get_bytes_by_index(&self, index: usize) -> OdnResult<&[u8]> {
        let entry = self.entries.get(index).ok_or_else(|| OdnError::EntryNotFound {
            archive: self.archive_name.clone(),
            entry: format!("#{}", index),
        })?;
        Ok(&self.mmap[entry.offset..entry.offset + entry.size])
    }

    /// 按名称（大小写无关）零拷贝返回 Ogg 字节切片。
    pub fn get_bytes_by_name(&self, name: &str) -> OdnResult<&[u8]> {
        let idx = self
            .by_name
            .get(&name.to_ascii_lowercase())
            .copied()
            .ok_or_else(|| OdnError::EntryNotFound {
                archive: self.archive_name.clone(),
                entry: name.to_string(),
            })?;
        self.get_bytes_by_index(idx)
    }
}

/// 完整外置资产只读 VFS（汇总全部 `data00~08.odn` 与 `snd/data00~05.odn`）。
pub struct GameVfs {
    root_dir: PathBuf,
    files_ci: HashMap<String, PathBuf>,
    /// `data00.odn`: 289 张背景/CG (`1024×768` BGR24 RLE)
    pub bg_pack: MappedOdn16,
    /// `data01.odn`: 176 张立绘 (`1024×768` BGRA32 RLE)
    pub chara_pack: MappedOdn16,
    /// `data02.odn`: 301 篇系统流控脚本（已解密）
    pub sysm_pack: DecryptedOdn16,
    /// `data03.odn`: 300 篇主线剧情脚本（已解密）
    pub scrp_pack: DecryptedOdn16,
    /// `data04.odn`: 126 条 SE（明文 Ogg）
    pub se_pack: MappedOdn24,
    /// `data05.odn`: 19 首 BGM（明文 Ogg）
    pub bgm_pack: MappedOdn24,
    /// `data06.odn`: 43 篇菜单布局脚本（已解密）
    pub menu_pack: DecryptedOdn16,
    /// `data07.odn`: 35 张系统 UI/特效 (`1024×768` BGR24 RLE + `data0033` 占位)
    pub ui_pack: MappedOdn16,
    /// `data08.odn`: 52 张角色名框 (`400×200` BGRA32 RLE)
    pub name_pack: MappedOdn16,
    /// `snd/data00~05.odn`: 6 个语音分包（3,540 条明文 Ogg），外置目录缺失时允许局部为 `None`。
    pub voice_packs: [Option<MappedOdn24>; 6],
}

impl GameVfs {
    /// 只读挂载外置游戏目录（支持直接指向 `game/` 目录或包含 `game/` 子目录的根目录）。
    pub fn open(root: impl AsRef<Path>) -> OdnResult<Self> {
        let root_path = Self::resolve_game_root(root.as_ref())?;
        let mut files_ci = HashMap::new();
        Self::scan_dir_ci(&root_path, &root_path, &mut files_ci)?;

        let need = |rel: &str| -> OdnResult<PathBuf> {
            let key = normalize_rel_path(rel);
            files_ci
                .get(&key)
                .cloned()
                .ok_or_else(|| OdnError::MissingAsset(rel.to_string()))
        };

        let bg_pack = MappedOdn16::open("data00.odn", &need("data00.odn")?)?;
        let chara_pack = MappedOdn16::open("data01.odn", &need("data01.odn")?)?;
        let sysm_pack = DecryptedOdn16::open("data02.odn", &need("data02.odn")?)?;
        let scrp_pack = DecryptedOdn16::open("data03.odn", &need("data03.odn")?)?;
        let se_pack = MappedOdn24::open("data04.odn", &need("data04.odn")?)?;
        let bgm_pack = MappedOdn24::open("data05.odn", &need("data05.odn")?)?;
        let menu_pack = DecryptedOdn16::open("data06.odn", &need("data06.odn")?)?;
        let ui_pack = MappedOdn16::open("data07.odn", &need("data07.odn")?)?;
        let name_pack = MappedOdn16::open("data08.odn", &need("data08.odn")?)?;

        let mut voice_packs: [Option<MappedOdn24>; 6] = [None, None, None, None, None, None];
        for (i, slot) in voice_packs.iter_mut().enumerate() {
            let rel = format!("snd/data{:02}.odn", i);
            if let Some(p) = files_ci.get(&rel) {
                *slot = Some(MappedOdn24::open(rel, p)?);
            }
        }

        Ok(Self {
            root_dir: root_path,
            files_ci,
            bg_pack,
            chara_pack,
            sysm_pack,
            scrp_pack,
            se_pack,
            bgm_pack,
            menu_pack,
            ui_pack,
            name_pack,
            voice_packs,
        })
    }

    /// 实际挂载的 `game/` 根目录。
    #[inline]
    pub fn root_dir(&self) -> &Path {
        &self.root_dir
    }

    /// 大小写无关探测目录是否包含 `data00.odn`（或 `game/data00.odn`），供 BYOA 预检复用。
    pub fn probe_game_root(input: &Path) -> Option<PathBuf> {
        Self::resolve_game_root(input).ok()
    }

    /// 后台/低内存告警时对全部已映射的 `Mmap`（最多 12 个）调用 `madvise(MADV_DONTNEED)` 归还物理页。
    /// 返回本次触发的 `Mmap` 数量（实盘全包为 12）。
    pub fn advise_dontneed(&self) -> usize {
        self.bg_pack.advise_dontneed();
        self.chara_pack.advise_dontneed();
        self.se_pack.advise_dontneed();
        self.bgm_pack.advise_dontneed();
        self.ui_pack.advise_dontneed();
        self.name_pack.advise_dontneed();
        let mut count = 6usize;
        for vp in self.voice_packs.iter().flatten() {
            vp.advise_dontneed();
            count += 1;
        }
        count
    }

    /// 大小写无关解析相对路径对应的磁盘只读文件。
    pub fn resolve_file(&self, rel: &str) -> Option<&Path> {
        self.files_ci.get(&normalize_rel_path(rel)).map(PathBuf::as_path)
    }

    /// 读取外置 `uif_config.json` 原始文本（缺失返回 `None`）。
    pub fn read_uif_config_str(&self) -> OdnResult<Option<String>> {
        match self.resolve_file("uif_config.json") {
            Some(p) => Ok(Some(fs::read_to_string(p)?)),
            None => Ok(None),
        }
    }

    /// 查找可选的外置 `.ogv` 宣传视频文件（如 `data06.odn` -> `snd/data06.ogv` 或 `movie/data06.ogv`）。
    /// 缺失时静默返回 `None`，绝不报错。
    pub fn resolve_optional_ogv(&self, odn_movie_name: &str) -> Option<&Path> {
        let stem = Path::new(odn_movie_name)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(odn_movie_name);
        let candidates = [
            format!("snd/{}.ogv", stem),
            format!("movie/{}.ogv", stem),
            format!("{}.ogv", stem),
        ];
        for c in candidates {
            if let Some(p) = self.resolve_file(&c) {
                return Some(p);
            }
        }
        None
    }

    /// 统计全部语音分包（`snd/data00~05.odn`）的有效语音总数。
    pub fn total_voice_count(&self) -> usize {
        self.voice_packs
            .iter()
            .filter_map(|p| p.as_ref().map(MappedOdn24::len))
            .sum()
    }

    /// 按语音银行（0..=5）与条目编号读取 Ogg 语音字节切片。
    pub fn get_voice_ogg(&self, bank: usize, voice_id: usize) -> OdnResult<&[u8]> {
        let pack = self
            .voice_packs
            .get(bank)
            .and_then(|p| p.as_ref())
            .ok_or_else(|| OdnError::MissingAsset(format!("snd/data{:02}.odn", bank)))?;
        pack.get_bytes_by_index(voice_id)
    }

    /// 通过脚本中类似 `"snd\\data01.odn"` 的路径与索引读取循环环境人声（BGCV）Ogg 字节切片。
    pub fn get_bgcv_ogg(&self, pack_path: &str, voice_id: usize) -> OdnResult<&[u8]> {
        let norm = normalize_rel_path(pack_path);
        // 解析出 snd/dataXX.odn 的 XX
        let bank_idx = norm
            .rsplit('/')
            .next()
            .and_then(|fname| fname.strip_prefix("data"))
            .and_then(|rest| rest.strip_suffix(".odn"))
            .and_then(|digits| digits.parse::<usize>().ok())
            .ok_or_else(|| OdnError::EntryNotFound {
                archive: pack_path.to_string(),
                entry: format!("#{}", voice_id),
            })?;
        self.get_voice_ogg(bank_idx, voice_id)
    }

    /// 只读定位原版 `Flag.odn`（优先 `<root>/data/Flag.odn`，其次 `<root>/../存档/data/Flag.odn`）。
    pub fn locate_original_flag_odn(&self) -> Option<PathBuf> {
        if let Some(p) = self.resolve_file("data/flag.odn") {
            return Some(p.to_path_buf());
        }
        if let Some(parent) = self.root_dir.parent() {
            let backup_dir = parent.join("存档").join("data");
            if let Ok(entries) = fs::read_dir(&backup_dir) {
                for ent in entries.flatten() {
                    if ent.file_name().to_string_lossy().eq_ignore_ascii_case("flag.odn") {
                        return Some(ent.path());
                    }
                }
            }
        }
        None
    }

    fn resolve_game_root(input: &Path) -> OdnResult<PathBuf> {
        if !input.exists() {
            return Err(OdnError::MissingAsset(input.display().to_string()));
        }
        // 检查当前目录是否直接包含 data00.odn（大小写无关）
        if Self::dir_has_file_ci(input, "data00.odn") {
            return Ok(input.to_path_buf());
        }
        // 检查是否存在 game/ 子目录
        if let Ok(entries) = fs::read_dir(input) {
            for ent in entries.flatten() {
                if ent.file_name().to_string_lossy().eq_ignore_ascii_case("game")
                    && ent.path().is_dir()
                    && Self::dir_has_file_ci(&ent.path(), "data00.odn")
                {
                    return Ok(ent.path());
                }
            }
        }
        Err(OdnError::MissingAsset(format!(
            "{} 下未找到 data00.odn",
            input.display()
        )))
    }

    fn dir_has_file_ci(dir: &Path, target: &str) -> bool {
        fs::read_dir(dir)
            .ok()
            .into_iter()
            .flatten()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case(target))
    }

    fn scan_dir_ci(
        base: &Path,
        dir: &Path,
        out: &mut HashMap<String, PathBuf>,
    ) -> OdnResult<()> {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.is_dir() {
                Self::scan_dir_ci(base, &path, out)?;
            } else if path.is_file() {
                if let Ok(rel) = path.strip_prefix(base) {
                    let key = normalize_rel_path(&rel.to_string_lossy());
                    out.insert(key, path);
                }
            }
        }
        Ok(())
    }
}
