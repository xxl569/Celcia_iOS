//! 独立 JSON 存读档、全局选项配置、自然解锁位图与只读全解锁预览开关。
//!
//! 严守师父裁决与 `/grill-me` 红线：
//! - 绝不回写原版 `Flag.odn` 或游戏目录任何文件；
//! - 「全 CG/回想预览开关」仅作为只读视图覆盖，严禁污染 `natural_omake_flags`。

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::catalog::MemoryFollowupBranch;
use crate::error::{OdnError, OdnResult};
use crate::flag::OriginalFlagData;
use crate::stage::{BacklogEntry, StageState};

/// 存档格式版本号。
pub const SAVE_FORMAT_VERSION: u32 = 1;
/// 常规存档槽位总数（8 页 × 8 槽 = 64 槽）。
pub const MAX_SAVE_SLOTS: usize = 64;

/// 角色名框显示样式（支持设置页实时切换）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum NamePlateStyle {
    /// 默认：原版 `data08.odn` 角色名框贴图。
    OriginalSprite,
    /// 简体中文高清名牌文本覆盖层。
    HdChineseLabel,
}

impl Default for NamePlateStyle {
    fn default() -> Self {
        Self::OriginalSprite
    }
}

/// 全局系统设置（对齐 `sysm0000` 初始值与 iOS 触控偏好）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GameOptions {
    pub master_volume: f32,
    pub bgm_volume: f32,
    pub bgm_muted: bool,
    pub se_volume: f32,
    pub se_muted: bool,
    pub voice_volume: f32,
    pub voice_muted: bool,
    pub bgse_volume: f32,
    pub bgse_muted: bool,
    pub bgcv_volume: f32,
    pub bgcv_muted: bool,
    /// 文字显示速度（0 = 瞬间，1..=100 越大越快）。
    pub text_speed: u8,
    /// 自动播放等待毫秒数。
    pub auto_wait_ms: u32,
    /// 是否允许快进未读文本。
    pub skip_unread: bool,
    /// 对话框背景颜色 RGBA（默认来自 `sysm0000`: `(16, 32, 152, 220)`）。
    pub window_color_rgba: [u8; 4],
    /// 名框样式（原版贴图 / 简体中文高清名牌）。
    pub name_plate_style: NamePlateStyle,
    /// 只读「全 CG/回想预览开关」：开启时仅在视图层放行展示，严禁写入自然解锁位图。
    pub unlock_all_preview: bool,
}

impl Default for GameOptions {
    fn default() -> Self {
        Self {
            master_volume: 1.0,
            bgm_volume: 0.8,
            bgm_muted: false,
            se_volume: 0.85,
            se_muted: false,
            voice_volume: 1.0,
            voice_muted: false,
            bgse_volume: 0.8,
            bgse_muted: false,
            bgcv_volume: 0.9,
            bgcv_muted: false,
            text_speed: 80,
            auto_wait_ms: 1500,
            skip_unread: false,
            window_color_rgba: [16, 32, 152, 220],
            name_plate_style: NamePlateStyle::OriginalSprite,
            unlock_all_preview: false,
        }
    }
}

/// 全局持久化进度（自然解锁位图 + 已读记录 + 系统设置）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GlobalProgress {
    pub version: u32,
    /// 自然游玩（及只读导入原版 `Flag.odn`）累积的 3 银行 `OmakeFlag` 位图。
    pub natural_omake_flags: [BTreeSet<u16>; 3],
    /// 按脚本编号记录的已读对白下标集合。
    pub read_messages: BTreeMap<u32, BTreeSet<usize>>,
    /// 已读过的主线脚本编号集合（用于 Chart 解锁高亮）。
    pub visited_scripts: BTreeSet<u32>,
    /// 全局系统选项。
    pub options: GameOptions,
}

impl Default for GlobalProgress {
    fn default() -> Self {
        Self {
            version: SAVE_FORMAT_VERSION,
            natural_omake_flags: [BTreeSet::new(), BTreeSet::new(), BTreeSet::new()],
            read_messages: BTreeMap::new(),
            visited_scripts: BTreeSet::new(),
            options: GameOptions::default(),
        }
    }
}

impl GlobalProgress {
    /// 自然游玩解锁指定 `OmakeFlag`。
    pub fn unlock_natural_omake(&mut self, bank: u8, flag_id: u16) {
        if let Some(set) = self.natural_omake_flags.get_mut(bank as usize) {
            set.insert(flag_id);
        }
    }

    /// 标记指定脚本某句对白已读。
    pub fn mark_message_read(&mut self, script_id: u32, msg_index: usize) {
        self.visited_scripts.insert(script_id);
        self.read_messages
            .entry(script_id)
            .or_default()
            .insert(msg_index);
    }

    /// 查询某句对白是否已读。
    pub fn is_message_read(&self, script_id: u32, msg_index: usize) -> bool {
        self.read_messages
            .get(&script_id)
            .is_some_and(|s| s.contains(&msg_index))
    }

    /// 严格查询自然解锁状态（不受 `unlock_all_preview` 预览开关影响）。
    pub fn is_naturally_unlocked(&self, bank: u8, flag_id: u16) -> bool {
        self.natural_omake_flags
            .get(bank as usize)
            .is_some_and(|s| s.contains(&flag_id))
    }

    /// 供 Gallery / Memory UI 查询的只读有效解锁视图。
    ///
    /// 当 `options.unlock_all_preview == true` 时仅返回 `true`，绝不修改 `natural_omake_flags`。
    pub fn is_gallery_or_memory_visible(&self, bank: u8, flag_id: u16) -> bool {
        if self.options.unlock_all_preview {
            return true;
        }
        self.is_naturally_unlocked(bank, flag_id)
    }

    /// 以只读方式合并原版 `Flag.odn` 中的自然解锁位图与已读状态（不会覆盖已有自然解锁）。
    pub fn import_original_flag_readonly(&mut self, orig: &OriginalFlagData) {
        for bank in 0..3 {
            for &fid in &orig.omake_banks[bank] {
                self.natural_omake_flags[bank].insert(fid);
            }
        }
        // 导入 512 脚本已读记录
        for script_id in 0..512usize {
            let base = script_id * 128;
            let slice = &orig.read_bitmap[base..base + 128];
            if slice.iter().all(|&b| b == 0) {
                continue;
            }
            self.visited_scripts.insert(script_id as u32);
            let entry = self.read_messages.entry(script_id as u32).or_default();
            for (byte_off, &b) in slice.iter().enumerate() {
                if b != 0 {
                    for bit in 0..8 {
                        if (b & (1u8 << bit)) != 0 {
                            entry.insert(byte_off * 8 + bit);
                        }
                    }
                }
            }
        }
    }
}

/// 单槽位 JSON 存档完整数据结构。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaveSlotData {
    pub version: u32,
    /// 保存时间戳（Unix 秒或格式化字符串）。
    pub saved_at: String,
    /// 章节标题摘要。
    pub chapter_title: String,
    /// 对白摘要（供存读档列表展示）。
    pub preview_text: String,
    /// 封面背景图 `bg_id`。
    pub thumb_bg_id: Option<u32>,
    /// 当前脚本编号。
    pub script_id: u32,
    /// 当前指令指针。
    pub pc: usize,
    /// 剧情计数器（`SetCount`/`AddCount`/`GetCount`）。
    pub counters: BTreeMap<u32, i32>,
    /// 完整舞台状态快照。
    pub stage: StageState,
    /// 履历快照。
    pub backlog: Vec<BacklogEntry>,
    /// 若在回想模式中存档，记录当前 `cp_id`。
    pub memory_mode_cp: Option<u32>,
    /// 本脚本当前已处理对白计数（用于精确恢复已读位图索引）。
    #[serde(default)]
    pub msg_index_in_script: usize,
    /// 回想 3 合 1 衍生后续分支暂存（防止跨存读档逃逸主线）。
    #[serde(default)]
    pub memory_followup_branches: Vec<MemoryFollowupBranch>,
    /// 回想 3 合 1 当前等待选择的子分支列表。
    #[serde(default)]
    pub memory_pending_choice_branches: Vec<MemoryFollowupBranch>,
}

/// 存档列表轻量摘要。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaveSlotSummary {
    pub slot_index: usize,
    pub saved_at: String,
    pub chapter_title: String,
    pub preview_text: String,
    pub thumb_bg_id: Option<u32>,
    pub script_id: u32,
}

/// 独立用户目录 JSON 存档存储器（仅写入应用沙盒目录，绝不触碰只读游戏目录）。
pub struct JsonSaveStore {
    save_dir: PathBuf,
}

impl JsonSaveStore {
    /// 绑定独立存档目录（不存在时自动创建）。
    pub fn new(save_dir: impl AsRef<Path>) -> OdnResult<Self> {
        let dir = save_dir.as_ref().to_path_buf();
        fs::create_dir_all(&dir)?;
        Ok(Self { save_dir: dir })
    }

    /// 存档根目录。
    #[inline]
    pub fn save_dir(&self) -> &Path {
        &self.save_dir
    }

    fn global_path(&self) -> PathBuf {
        self.save_dir.join("global.json")
    }

    fn quick_save_path(&self) -> PathBuf {
        self.save_dir.join("qsave.json")
    }

    fn slot_path(&self, slot_index: usize) -> OdnResult<PathBuf> {
        if slot_index >= MAX_SAVE_SLOTS {
            return Err(OdnError::SaveError(format!(
                "存档槽位越界: {} (上限 {})",
                slot_index, MAX_SAVE_SLOTS
            )));
        }
        Ok(self.save_dir.join(format!("save_{:02}.json", slot_index)))
    }

    /// 原子写入 JSON 文件。
    fn write_json_atomic<T: Serialize>(path: &Path, value: &T) -> OdnResult<()> {
        let json = serde_json::to_string_pretty(value)
            .map_err(|e| OdnError::SaveError(e.to_string()))?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, json.as_bytes())?;
        fs::rename(&tmp, path)?;
        Ok(())
    }

    /// 保存全局进度与设置。
    pub fn save_global(&self, global: &GlobalProgress) -> OdnResult<()> {
        Self::write_json_atomic(&self.global_path(), global)
    }

    /// 加载全局进度与设置（不存在则返回默认值）。
    pub fn load_global(&self) -> OdnResult<GlobalProgress> {
        let p = self.global_path();
        if !p.exists() {
            return Ok(GlobalProgress::default());
        }
        let s = fs::read_to_string(&p)?;
        serde_json::from_str(&s).map_err(|e| OdnError::SaveError(e.to_string()))
    }

    /// 写入普通存档槽位。
    pub fn save_slot(&self, slot_index: usize, data: &SaveSlotData) -> OdnResult<()> {
        let p = self.slot_path(slot_index)?;
        Self::write_json_atomic(&p, data)
    }

    /// 读取普通存档槽位。
    pub fn load_slot(&self, slot_index: usize) -> OdnResult<Option<SaveSlotData>> {
        let p = self.slot_path(slot_index)?;
        if !p.exists() {
            return Ok(None);
        }
        let s = fs::read_to_string(&p)?;
        let data = serde_json::from_str(&s).map_err(|e| OdnError::SaveError(e.to_string()))?;
        Ok(Some(data))
    }

    /// 删除指定普通存档槽位（不存在时安全返回 `false`）。
    pub fn delete_slot(&self, slot_index: usize) -> OdnResult<bool> {
        let p = self.slot_path(slot_index)?;
        if !p.exists() {
            return Ok(false);
        }
        fs::remove_file(&p)?;
        Ok(true)
    }

    /// 写入快速存档（Q.Save）。
    pub fn save_quick(&self, data: &SaveSlotData) -> OdnResult<()> {
        Self::write_json_atomic(&self.quick_save_path(), data)
    }

    /// 读取快速存档（Q.Load）。
    pub fn load_quick(&self) -> OdnResult<Option<SaveSlotData>> {
        let p = self.quick_save_path();
        if !p.exists() {
            return Ok(None);
        }
        let s = fs::read_to_string(&p)?;
        let data = serde_json::from_str(&s).map_err(|e| OdnError::SaveError(e.to_string()))?;
        Ok(Some(data))
    }

    /// 列举已有存档摘要列表。
    pub fn list_slot_summaries(&self) -> OdnResult<Vec<SaveSlotSummary>> {
        let mut out = Vec::new();
        for idx in 0..MAX_SAVE_SLOTS {
            if let Some(d) = self.load_slot(idx)? {
                out.push(SaveSlotSummary {
                    slot_index: idx,
                    saved_at: d.saved_at,
                    chapter_title: d.chapter_title,
                    preview_text: d.preview_text,
                    thumb_bg_id: d.thumb_bg_id,
                    script_id: d.script_id,
                });
            }
        }
        Ok(out)
    }
}
