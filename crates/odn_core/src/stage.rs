//! 确定性舞台状态、Dirty Flags、履历（Backlog）与 50~100 步 Rollback 环形快照。

use std::collections::{BTreeMap, VecDeque};

use serde::{Deserialize, Serialize};

use crate::catalog::MemoryFollowupBranch;
use crate::image::{STAGE_HEIGHT, STAGE_WIDTH};
use crate::text::character_display_name;

/// 固定立绘槽位总数（实证 `data03.odn` 仅使用槽位 `0`、`1`、`2`）。
pub const CHARA_SLOT_COUNT: usize = 3;
/// 默认 Rollback 快照容量（蓝图要求 50~100 步，默认 80 步）。
pub const DEFAULT_ROLLBACK_CAPACITY: usize = 80;
/// 履历默认上限。
pub const DEFAULT_BACKLOG_CAPACITY: usize = 200;

/// 增量同步脏标记位掩码（Batch 2 GDExtension 据此仅更新变化槽位，零无效上传）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DirtyFlags(pub u32);

impl DirtyFlags {
    pub const NONE: u32 = 0;
    pub const BACKGROUND: u32 = 1 << 0;
    pub const CHARA_0: u32 = 1 << 1;
    pub const CHARA_1: u32 = 1 << 2;
    pub const CHARA_2: u32 = 1 << 3;
    pub const NAME_WINDOW: u32 = 1 << 4;
    pub const MESSAGE: u32 = 1 << 5;
    pub const WINDOW_VISIBILITY: u32 = 1 << 6;
    pub const AUDIO_BGM: u32 = 1 << 7;
    pub const AUDIO_SE: u32 = 1 << 8;
    pub const AUDIO_VOICE: u32 = 1 << 9;
    pub const AUDIO_BGSE: u32 = 1 << 10;
    pub const AUDIO_BGCV: u32 = 1 << 11;
    pub const SCREEN_EFFECT: u32 = 1 << 12;
    pub const CHOICE: u32 = 1 << 13;
    pub const ALL: u32 = (1 << 14) - 1;

    /// 设置标记位。
    #[inline]
    pub fn mark(&mut self, bits: u32) {
        self.0 |= bits;
    }

    /// 按立绘槽位号设置脏标记。
    #[inline]
    pub fn mark_chara(&mut self, slot: usize) {
        match slot {
            0 => self.mark(Self::CHARA_0),
            1 => self.mark(Self::CHARA_1),
            2 => self.mark(Self::CHARA_2),
            _ => {}
        }
    }

    /// 检查是否包含任意指定位。
    #[inline]
    pub fn has(&self, bits: u32) -> bool {
        (self.0 & bits) != 0
    }

    /// 读取并清零脏标记。
    #[inline]
    pub fn take(&mut self) -> u32 {
        let v = self.0;
        self.0 = 0;
        v
    }
}

/// 单个固定立绘槽位状态（所有几何字段均带 `#[serde(default)]` 兼容旧存档反序列化）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CharaSlotState {
    pub chara_id: u32,
    pub mask_id: u32,
    #[serde(default)]
    pub dst_x: i32,
    #[serde(default)]
    pub dst_y: i32,
    #[serde(default)]
    pub width: i32,
    #[serde(default)]
    pub height: i32,
    #[serde(default)]
    pub src_x: i32,
    #[serde(default)]
    pub src_y: i32,
    pub visible: bool,
}

impl CharaSlotState {
    /// 返回规范化后的 `(dst_x, dst_y, width, height, src_x, src_y)`；
    /// 缺省或 `width <= 0 || height <= 0` 时安全回退整屏 `(0, 0, 1024, 768, 0, 0)`。
    #[inline]
    pub fn normalized_rect(&self) -> (i32, i32, i32, i32, i32, i32) {
        if self.width <= 0 || self.height <= 0 {
            (0, 0, STAGE_WIDTH as i32, STAGE_HEIGHT as i32, 0, 0)
        } else {
            (
                self.dst_x,
                self.dst_y,
                self.width,
                self.height,
                self.src_x,
                self.src_y,
            )
        }
    }
}

/// 屏幕转场/演出特效快照（推送给 Godot Shader 执行）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ScreenEffect {
    None,
    FadeOut {
        bg_id: u32,
        speed: i32,
    },
    FadeIn {
        speed: i32,
    },
    PatternTransition {
        pattern_id: u32,
        speed: i32,
        mode: i32,
    },
    Shake {
        kind: i32,
        intensity: i32,
        duration_ms: u32,
    },
    Wait {
        ms: u32,
    },
}

impl Default for ScreenEffect {
    fn default() -> Self {
        Self::None
    }
}

/// 等待玩家决策的分支选项。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingChoice {
    pub options: Vec<String>,
    pub omake_flags: Vec<u16>,
    pub is_timed: bool,
    pub timeout_sec: Option<i32>,
}

/// 单条对白履历记录（支持语音重播与回滚定位）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BacklogEntry {
    pub script_id: u32,
    pub pc: usize,
    pub name_id: Option<u32>,
    pub speaker_name: String,
    pub text: String,
    pub voice: Option<(u8, u32)>,
}

/// 完整舞台状态快照（纯数据，支持确定性 JSON 存读档与 Rollback 还原）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StageState {
    /// 当前章节标题（来自 `%SetTitle`）。
    pub chapter_title: String,
    /// 当前背景图 ID（`data00.odn`）。
    pub bg_id: Option<u32>,
    /// 屏幕是否处于黑屏/淡出遮罩状态。
    pub faded_out: bool,
    /// 当前淡出遮罩对应的 `data00.odn` 纯色背景 ID（如 `8`=黑、`9`=白、`10`=红），避免被 `SetWait` 丢失。
    #[serde(default)]
    pub fade_bg_id: Option<u32>,
    /// 本句对白进入 `SetMessage` 前是否已读（供 `skip_unread == false` 精准停快进）。
    #[serde(default)]
    pub current_msg_was_read: bool,
    /// 3 个固定立绘槽位。
    pub chara_slots: [Option<CharaSlotState>; CHARA_SLOT_COUNT],
    /// 当前名框角色 ID（`None` 或 `Some(0)` 为无名框）。
    pub name_id: Option<u32>,
    /// 当前简体中文名牌文本。
    pub speaker_name: String,
    /// 当前格式化后的对白文本。
    pub message_text: String,
    /// 对白 RGB 颜色。
    pub message_color: [u8; 3],
    /// 对话框是否可见。
    pub window_visible: bool,
    /// 当前 BGM 曲目 ID（`data05.odn`）。
    pub bgm_id: Option<u32>,
    /// 最近触发的单次 SE（供表現层一次性播放）。
    pub pending_se_id: Option<u32>,
    /// 最近触发的单次语音 `(bank, voice_id)`。
    pub pending_voice: Option<(u8, u32)>,
    /// 已预载的 BGSE 映射 `slot -> se_id`。
    pub loaded_bgse: BTreeMap<u32, u32>,
    /// 当前激活循环的 BGSE 槽位列表。
    pub active_bgse_slots: Vec<u32>,
    /// 已预载的 BGCV 映射 `slot -> (pack_path, voice_id)`。
    pub loaded_bgcv: BTreeMap<u32, (String, u32)>,
    /// 当前激活循环的 BGCV 槽位列表。
    pub active_bgcv_slots: Vec<u32>,
    /// 最近一次屏幕特效。
    pub screen_effect: ScreenEffect,
    /// 待玩家选择的分支选项（非空时 VM 挂起等待选择）。
    pub pending_choice: Option<PendingChoice>,
}

impl Default for StageState {
    fn default() -> Self {
        Self {
            chapter_title: String::new(),
            bg_id: None,
            faded_out: false,
            fade_bg_id: None,
            current_msg_was_read: false,
            chara_slots: [None, None, None],
            name_id: None,
            speaker_name: String::new(),
            message_text: String::new(),
            message_color: [255, 255, 255],
            window_visible: false,
            bgm_id: None,
            pending_se_id: None,
            pending_voice: None,
            loaded_bgse: BTreeMap::new(),
            active_bgse_slots: Vec::new(),
            loaded_bgcv: BTreeMap::new(),
            active_bgcv_slots: Vec::new(),
            screen_effect: ScreenEffect::None,
            pending_choice: None,
        }
    }
}

impl StageState {
    /// 同步设置名框角色 ID 并自动刷新简体中文高清名牌文本。
    pub fn set_name_window(&mut self, name_id: u32) {
        if name_id == 0 {
            self.name_id = None;
            self.speaker_name.clear();
        } else {
            self.name_id = Some(name_id);
            self.speaker_name = character_display_name(name_id).to_string();
        }
    }

    /// 消费并清零本帧一次性触发的 SE 与 Voice 播放请求。
    pub fn take_one_shot_audio(&mut self) -> (Option<u32>, Option<(u8, u32)>) {
        (self.pending_se_id.take(), self.pending_voice.take())
    }
}

/// 单步 Rollback 完整状态快照（支持任意对白句无损回滚）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RollbackSnapshot {
    pub script_id: u32,
    pub pc: usize,
    pub counters: BTreeMap<u32, i32>,
    pub stage: StageState,
    pub memory_mode_cp: Option<u32>,
    #[serde(default)]
    pub msg_index_in_script: usize,
    #[serde(default)]
    pub backlog_total_pushed: u64,
    #[serde(default)]
    pub memory_followup_branches: Vec<MemoryFollowupBranch>,
    #[serde(default)]
    pub memory_pending_choice_branches: Vec<MemoryFollowupBranch>,
}

/// 50~100 步固定容量环形 Rollback 缓冲。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RollbackBuffer {
    capacity: usize,
    items: VecDeque<RollbackSnapshot>,
}

impl Default for RollbackBuffer {
    fn default() -> Self {
        Self::new(DEFAULT_ROLLBACK_CAPACITY)
    }
}

impl RollbackBuffer {
    /// 创建 Rollback 缓冲，容量钳制在 `[50, 100]` 步区间。
    pub fn new(capacity: usize) -> Self {
        let clamped = capacity.clamp(50, 100);
        Self {
            capacity: clamped,
            items: VecDeque::with_capacity(clamped),
        }
    }

    /// 推入新快照，超出容量时淘汰最早记录。
    pub fn push(&mut self, snap: RollbackSnapshot) {
        if self.items.len() >= self.capacity {
            self.items.pop_front();
        }
        self.items.push_back(snap);
    }

    /// 弹出上一步快照用于回滚。
    pub fn pop(&mut self) -> Option<RollbackSnapshot> {
        self.items.pop_back()
    }

    /// 当前已记录步数。
    #[inline]
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// 是否为空。
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// 允许的最大步数容量。
    #[inline]
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// 清空全部回滚历史。
    pub fn clear(&mut self) {
        self.items.clear();
    }
}
