//! VALKYRIA ODN 53 指令确定性主线虚拟机（VM）。
//!
//! 职责：
//! - 严格执行 `data03.odn` 的全部 53 种主线指令，维护单一权威状态源；
//! - 支持分支选择（`SetSelectEx+` / `SetSelectTM`）、条件分支（`GetCount` / `GetOmake`）；
//! - 支持 50~100 步无损 Rollback 快照、JSON 存读档往返恢复、Backlog 履历记录；
//! - 支持回想模式（`CP_Start` ~ `CP_End` 区间播放与自动收尾）及离线空跑审计。

use std::collections::{BTreeMap, VecDeque};

use crate::catalog::{MemoryEntry, MemoryFollowupBranch};
use crate::error::{OdnError, OdnResult};
use crate::image::{STAGE_HEIGHT, STAGE_WIDTH};
use crate::save::{GlobalProgress, SaveSlotData, SAVE_FORMAT_VERSION};
use crate::script::{OdnCommand, ParsedScript, ScriptItem};
use crate::stage::{
    BacklogEntry, CharaSlotState, DirtyFlags, PendingChoice, RollbackBuffer, RollbackSnapshot,
    ScreenEffect, StageState, CHARA_SLOT_COUNT, DEFAULT_BACKLOG_CAPACITY,
    DEFAULT_ROLLBACK_CAPACITY,
};
use crate::text::format_message_text;

/// 单次推进最大连续指令步数防死循环保险丝。
const MAX_COMMANDS_PER_STEP: usize = 8192;

/// VM 推进让出结果（通知 Godot 表现层当前应等待何种交互）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VmYield {
    /// 等待玩家点击推进下一句对白/画面（命中 `%MoveAll`）。
    WaitClick,
    /// 等待玩家点击分支选项（命中 `%SetSelectEx+` 或 `%SetSelectTM`）。
    WaitChoice(PendingChoice),
    /// 等待定时演出（命中 `%SetWait(ms)`）。
    WaitTimer(u32),
    /// 抵达结局系统跳转（命中 `%LoadSysScript(sysm_id)`，如 `0031` Staff）。
    EndingReached { sysm_id: u32 },
    /// 回想模式结束（命中 `%CP_End(cp_id)`）。
    MemoryEnded { cp_id: u32 },
    /// 脚本自然抵达 `$` 结束符且无后续跳转。
    ScriptEnded,
}

/// 离线空跑统计（用于全 300 篇主线剧本自动化验真）。
#[derive(Debug, Clone, Default)]
pub struct DryRunStats {
    pub steps: usize,
    pub clicks: usize,
    pub choices: usize,
    pub waits: usize,
    pub endings: usize,
    pub scripts_visited: usize,
}

/// VALKYRIA ODN 主线确定性虚拟机。
pub struct OdnVm {
    scripts: BTreeMap<u32, ParsedScript>,
    script_id: u32,
    pc: usize,
    /// 剧情计数器表（`SetCount` / `AddCount` / `GetCount`）。
    pub counters: BTreeMap<u32, i32>,
    /// 全局进度与解锁位图。
    pub global: GlobalProgress,
    /// 当前舞台权威状态。
    pub stage: StageState,
    /// 增量脏标记。
    pub dirty: DirtyFlags,
    /// 履历环形队列。
    pub backlog: VecDeque<BacklogEntry>,
    /// 50~100 步 Rollback 快照环。
    pub rollback: RollbackBuffer,
    /// 当前是否处于回想模式（记录目标 `cp_id`）。
    pub memory_mode_cp: Option<u32>,
    /// 当前回想条目主段 `%CP_End` 后待衔接的 3 合 1 衍生分支列表。
    memory_followup_branches: Vec<MemoryFollowupBranch>,
    /// 当前等待玩家选择的回想衍生分支候选列表。
    memory_pending_choice_branches: Vec<MemoryFollowupBranch>,
    /// 本脚本累计已处理对白计数（用于已读位图索引）。
    msg_index_in_script: usize,
    /// 履历历史单调累计写入次数（配合 Rollback 精确截断尾部履历，即使已满 200 条滚动淘汰也零错位）。
    backlog_total_pushed: u64,
    /// 当前交互停顿点快照（下次推进离开本句/本选项时压入 `rollback`，保证首次回滚即退回上一句）。
    current_checkpoint: Option<RollbackSnapshot>,
}

impl OdnVm {
    /// 使用已解析的全部 `data03.odn` 脚本与全局进度构建 VM。
    pub fn new(scripts: BTreeMap<u32, ParsedScript>, global: GlobalProgress) -> Self {
        Self {
            scripts,
            script_id: 0,
            pc: 0,
            counters: BTreeMap::new(),
            global,
            stage: StageState::default(),
            dirty: DirtyFlags(DirtyFlags::ALL),
            backlog: VecDeque::with_capacity(DEFAULT_BACKLOG_CAPACITY),
            rollback: RollbackBuffer::new(DEFAULT_ROLLBACK_CAPACITY),
            memory_mode_cp: None,
            memory_followup_branches: Vec::new(),
            memory_pending_choice_branches: Vec::new(),
            msg_index_in_script: 0,
            backlog_total_pushed: 0,
            current_checkpoint: None,
        }
    }

    /// 配置 Rollback 容量（强制钳制在 `50..=100` 步）。
    pub fn set_rollback_capacity(&mut self, capacity: usize) {
        self.rollback = RollbackBuffer::new(capacity);
    }

    /// 当前脚本编号。
    #[inline]
    pub fn current_script_id(&self) -> u32 {
        self.script_id
    }

    /// 当前指令指针。
    #[inline]
    pub fn current_pc(&self) -> usize {
        self.pc
    }

    /// 已装载的脚本总数（实证为 300）。
    #[inline]
    pub fn script_count(&self) -> usize {
        self.scripts.len()
    }

    /// 开启新游戏（从 `scrp0000` 起跑，清理本局临时状态，保留全局自然解锁位图）。
    pub fn start_new_game(&mut self) -> OdnResult<()> {
        self.start_at_script(0)
    }

    /// 从指定主线脚本编号直跳启动（用于 Chart 流程图直跳与本地调试断点）。
    pub fn start_at_script(&mut self, script_id: u32) -> OdnResult<()> {
        if !self.scripts.contains_key(&script_id) {
            return Err(OdnError::VmRuntime(format!(
                "目标脚本 scrp{:04} 不存在",
                script_id
            )));
        }
        self.script_id = script_id;
        self.pc = 0;
        self.counters.clear();
        self.stage = StageState::default();
        self.backlog.clear();
        self.rollback.clear();
        self.memory_mode_cp = None;
        self.memory_followup_branches.clear();
        self.memory_pending_choice_branches.clear();
        self.msg_index_in_script = 0;
        self.backlog_total_pushed = 0;
        self.current_checkpoint = None;
        self.global.visited_scripts.insert(script_id);
        self.dirty = DirtyFlags(DirtyFlags::ALL);
        Ok(())
    }

    /// 从指定主线脚本直跳启动并注入初始路线计数器（用于 Chart 流程图直跳中后期节点防 `GetCount` 锁死）。
    pub fn start_at_script_with_counters(
        &mut self,
        script_id: u32,
        initial_counters: &BTreeMap<u32, i32>,
    ) -> OdnResult<()> {
        self.start_at_script(script_id)?;
        for (&k, &v) in initial_counters {
            self.counters.insert(k, v);
        }
        Ok(())
    }

    /// 从静态目录中的指定回想条目启动（预载 BGSE/BGCV 与封面背景，直跳 `%CP_Start(cp_id)`）。
    pub fn start_memory(&mut self, entry: &MemoryEntry) -> OdnResult<()> {
        self.start_at_script(entry.script_id)?;
        let scrp = self.scripts.get(&entry.script_id).ok_or_else(|| {
            OdnError::VmRuntime(format!("回想目标脚本 scrp{:04} 不存在", entry.script_id))
        })?;
        if let Some(cp_pc) = scrp.find_cp_start(entry.cp_id) {
            self.pc = cp_pc + 1;
        }
        self.memory_mode_cp = Some(entry.cp_id);
        self.memory_followup_branches = entry.followup_branches.clone();
        self.memory_pending_choice_branches.clear();
        self.stage.chapter_title = entry.title.clone();
        self.stage.bg_id = Some(entry.stage_bg_id);
        self.stage.window_visible = true;
        for &(se_id, slot) in &entry.preload_bgse {
            self.stage.loaded_bgse.insert(slot, se_id);
        }
        for (pack, vid, slot) in &entry.preload_bgcv {
            self.stage.loaded_bgcv.insert(*slot, (pack.clone(), *vid));
        }
        self.dirty = DirtyFlags(DirtyFlags::ALL);
        Ok(())
    }

    /// 单步推进 VM 直到命中下一个交互让出点（点击 / 分支选择 / 定时 / 结局 / 结束）。
    pub fn step_until_yield(&mut self) -> OdnResult<VmYield> {
        if let Some(choice) = self.stage.pending_choice.clone() {
            return Ok(VmYield::WaitChoice(choice));
        }

        // 离开当前交互停顿点推进新句前，将当前停顿点快照压入 Rollback 环（确保首次回滚立即退回上一句）
        if let Some(prev_snap) = self.current_checkpoint.take() {
            self.rollback.push(prev_snap);
        }

        let mut executed = 0usize;
        loop {
            executed += 1;
            if executed > MAX_COMMANDS_PER_STEP {
                return Err(OdnError::VmRuntime(format!(
                    "脚本 scrp{:04} pc={} 超出单步最大指令限制（疑似死循环）",
                    self.script_id, self.pc
                )));
            }

            let item_opt = self
                .scripts
                .get(&self.script_id)
                .and_then(|s| s.items.get(self.pc))
                .cloned();

            let Some(item) = item_opt else {
                return Ok(VmYield::ScriptEnded);
            };

            match item {
                ScriptItem::Label { .. } => {
                    self.pc += 1;
                }
                ScriptItem::End { .. } => {
                    self.pc += 1;
                    return Ok(VmYield::ScriptEnded);
                }
                ScriptItem::Command { cmd, .. } => {
                    if let Some(yielded) = self.execute_command(cmd)? {
                        // 仅在交互停顿点（WaitClick / WaitChoice）记录当前停顿点快照
                        if matches!(yielded, VmYield::WaitClick | VmYield::WaitChoice(_)) {
                            self.current_checkpoint = Some(self.capture_snapshot());
                        }
                        return Ok(yielded);
                    }
                }
            }
        }
    }

    /// 提交玩家的分支选项选择（`choice_index` 为 0-based），并立即跳转到对应 `#label` 分支。
    pub fn choose(&mut self, choice_index: usize) -> OdnResult<()> {
        let Some(choice) = self.stage.pending_choice.as_ref() else {
            return Err(OdnError::VmRuntime("当前并不处于等待选项状态".to_string()));
        };
        if choice_index >= choice.options.len() {
            return Err(OdnError::VmRuntime(format!(
                "选项索引 {} 越界（共 {} 项）",
                choice_index,
                choice.options.len()
            )));
        }
        // 在修改选项状态前，将当前选项停顿点压入 Rollback，支持选完后回滚重选
        if let Some(prev_snap) = self.current_checkpoint.take() {
            self.rollback.push(prev_snap);
        }
        let choice = self.stage.pending_choice.take().unwrap();
        if let Some(&fid) = choice.omake_flags.get(choice_index) {
            if fid > 0 {
                self.global.unlock_natural_omake(1, fid);
            }
        }
        self.dirty.mark(DirtyFlags::CHOICE);

        // 若处于 3 合 1 回想衍生分支选择态（如第 27 格 sysm0227 -> sysm0228），直接切入所选子分支脚本
        if !self.memory_pending_choice_branches.is_empty() {
            let branches = std::mem::take(&mut self.memory_pending_choice_branches);
            let chosen = &branches[choice_index];
            return self.enter_memory_followup_branch(chosen);
        }

        // 在当前 pc 之后查找第 choice_index 个分支标签（兼容 #0/#1 与 #1/#2）
        let scrp = self
            .scripts
            .get(&self.script_id)
            .ok_or_else(|| OdnError::VmRuntime(format!("脚本 {} 不存在", self.script_id)))?;
        if let Some(target_pc) = scrp.find_nth_label_after(self.pc, choice_index) {
            self.pc = target_pc + 1;
        }
        Ok(())
    }

    /// 执行一步 Rollback 回滚（恢复上一对白/选择节点完整舞台、变量、已读计数、履历与指令指针）。
    pub fn rollback_step(&mut self) -> bool {
        let Some(snap) = self.rollback.pop() else {
            return false;
        };
        // 按单调推送计数差值精确截断尾部履历，避免重复写入或越界错位
        let drop_cnt = self
            .backlog_total_pushed
            .saturating_sub(snap.backlog_total_pushed) as usize;
        for _ in 0..drop_cnt {
            self.backlog.pop_back();
        }
        self.backlog_total_pushed = snap.backlog_total_pushed;

        self.script_id = snap.script_id;
        self.pc = snap.pc;
        self.counters = snap.counters.clone();
        self.stage = snap.stage.clone();
        self.memory_mode_cp = snap.memory_mode_cp;
        self.msg_index_in_script = snap.msg_index_in_script;
        self.memory_followup_branches = snap.memory_followup_branches.clone();
        self.memory_pending_choice_branches = snap.memory_pending_choice_branches.clone();
        self.current_checkpoint = Some(snap);
        self.dirty = DirtyFlags(DirtyFlags::ALL);
        true
    }

    /// 显式退出回想模式并清空所有回想分支暂存队列。
    pub fn clear_memory_mode(&mut self) {
        self.memory_mode_cp = None;
        self.memory_followup_branches.clear();
        self.memory_pending_choice_branches.clear();
    }

    /// 导出当前状态为可持久化 JSON 存档槽位数据。
    pub fn to_save_slot(&self, saved_at: impl Into<String>) -> SaveSlotData {
        let preview = if self.stage.message_text.is_empty() {
            self.stage.chapter_title.clone()
        } else {
            self.stage.message_text.chars().take(48).collect()
        };
        SaveSlotData {
            version: SAVE_FORMAT_VERSION,
            saved_at: saved_at.into(),
            chapter_title: self.stage.chapter_title.clone(),
            preview_text: preview,
            thumb_bg_id: self.stage.bg_id,
            script_id: self.script_id,
            pc: self.pc,
            counters: self.counters.clone(),
            stage: self.stage.clone(),
            backlog: self.backlog.iter().cloned().collect(),
            memory_mode_cp: self.memory_mode_cp,
            msg_index_in_script: self.msg_index_in_script,
            memory_followup_branches: self.memory_followup_branches.clone(),
            memory_pending_choice_branches: self.memory_pending_choice_branches.clone(),
        }
    }

    /// 从 JSON 存档槽位完整恢复 VM 与舞台状态（并置 `DirtyFlags::ALL` 通知表现层整帧重绘）。
    pub fn load_save_slot(&mut self, data: &SaveSlotData) -> OdnResult<()> {
        if !self.scripts.contains_key(&data.script_id) {
            return Err(OdnError::SaveError(format!(
                "存档指向的脚本 scrp{:04} 不存在",
                data.script_id
            )));
        }
        self.script_id = data.script_id;
        self.pc = data.pc;
        self.counters = data.counters.clone();
        self.stage = data.stage.clone();
        self.backlog = data.backlog.iter().cloned().collect();
        self.backlog_total_pushed = self.backlog.len() as u64;
        self.memory_mode_cp = data.memory_mode_cp;
        self.msg_index_in_script = data.msg_index_in_script;
        self.memory_followup_branches = data.memory_followup_branches.clone();
        self.memory_pending_choice_branches = data.memory_pending_choice_branches.clone();
        self.rollback.clear();
        self.current_checkpoint = Some(self.capture_snapshot());
        self.dirty = DirtyFlags(DirtyFlags::ALL);
        Ok(())
    }

    /// 离线空跑单篇脚本（用于 300 篇全剧本回归验真：遇到选项固定选 0，遇到跨脚本跳转不离开单篇计数上限）。
    pub fn dry_run_single_script(
        &mut self,
        script_id: u32,
        max_yields: usize,
    ) -> OdnResult<DryRunStats> {
        self.start_at_script(script_id)?;
        let mut stats = DryRunStats::default();
        let mut visited = std::collections::BTreeSet::new();
        visited.insert(script_id);

        for _ in 0..max_yields {
            stats.steps += 1;
            let y = self.step_until_yield()?;
            visited.insert(self.script_id);
            match y {
                VmYield::WaitClick => {
                    stats.clicks += 1;
                    self.stage.take_one_shot_audio();
                }
                VmYield::WaitChoice(_) => {
                    stats.choices += 1;
                    self.choose(0)?;
                }
                VmYield::WaitTimer(_) => {
                    stats.waits += 1;
                }
                VmYield::EndingReached { .. } => {
                    stats.endings += 1;
                    break;
                }
                VmYield::MemoryEnded { .. } | VmYield::ScriptEnded => {
                    break;
                }
            }
            // 若已跳转到其他脚本，再走一小段后即停止，确保单篇空跑时间极短且不重复跑整部主线
            if self.script_id != script_id && stats.steps >= 16 {
                break;
            }
        }
        stats.scripts_visited = visited.len();
        Ok(stats)
    }

    fn capture_snapshot(&self) -> RollbackSnapshot {
        let mut stage_snap = self.stage.clone();
        // 避免回滚时意外重播一次性音效或已过期震屏
        stage_snap.pending_se_id = None;
        if matches!(stage_snap.screen_effect, ScreenEffect::Shake { .. }) {
            stage_snap.screen_effect = ScreenEffect::None;
        }
        RollbackSnapshot {
            script_id: self.script_id,
            pc: self.pc,
            counters: self.counters.clone(),
            stage: stage_snap,
            memory_mode_cp: self.memory_mode_cp,
            msg_index_in_script: self.msg_index_in_script,
            backlog_total_pushed: self.backlog_total_pushed,
            memory_followup_branches: self.memory_followup_branches.clone(),
            memory_pending_choice_branches: self.memory_pending_choice_branches.clone(),
        }
    }

    fn record_backlog(&mut self) {
        if self.stage.message_text.is_empty() {
            return;
        }
        if self.backlog.len() >= DEFAULT_BACKLOG_CAPACITY {
            self.backlog.pop_front();
        }
        self.backlog.push_back(BacklogEntry {
            script_id: self.script_id,
            pc: self.pc,
            name_id: self.stage.name_id,
            speaker_name: self.stage.speaker_name.clone(),
            text: self.stage.message_text.clone(),
            voice: self.stage.pending_voice,
        });
        self.backlog_total_pushed += 1;
    }

    fn execute_command(&mut self, cmd: OdnCommand) -> OdnResult<Option<VmYield>> {
        match cmd {
            OdnCommand::SetNameWindow { name_id, .. } => {
                self.stage.set_name_window(name_id);
                self.dirty.mark(DirtyFlags::NAME_WINDOW);
                self.pc += 1;
            }
            OdnCommand::SetMessage { text, r, g, b } => {
                self.stage.message_text = format_message_text(&text);
                self.stage.message_color = [r, g, b];
                self.stage.window_visible = true;
                // P0-8: 先记录进入本句前是否已读，再写入已读位图，供 skip_unread=false 精准停快进
                let was_read = self
                    .global
                    .is_message_read(self.script_id, self.msg_index_in_script);
                self.stage.current_msg_was_read = was_read;
                self.global
                    .mark_message_read(self.script_id, self.msg_index_in_script);
                self.msg_index_in_script += 1;
                self.dirty
                    .mark(DirtyFlags::MESSAGE | DirtyFlags::WINDOW_VISIBILITY);
                self.pc += 1;
            }
            OdnCommand::MoveAll { .. } => {
                self.record_backlog();
                self.pc += 1;
                return Ok(Some(VmYield::WaitClick));
            }
            OdnCommand::SetCVEx { voice_id, bank } => {
                self.stage.pending_voice = Some((bank, voice_id));
                self.dirty.mark(DirtyFlags::AUDIO_VOICE);
                self.pc += 1;
            }
            OdnCommand::StopCV => {
                self.stage.pending_voice = None;
                self.dirty.mark(DirtyFlags::AUDIO_VOICE);
                self.pc += 1;
            }
            OdnCommand::SetCharactorEx {
                chara_id,
                mask_id,
                dst_x,
                dst_y,
                width,
                height,
                src_x,
                src_y,
                slot,
            }
            | OdnCommand::ChangeCharactorEx {
                chara_id,
                mask_id,
                dst_x,
                dst_y,
                width,
                height,
                src_x,
                src_y,
                slot,
            } => {
                let idx = slot as usize;
                if idx < CHARA_SLOT_COUNT {
                    let (nx, ny, nw, nh, nsx, nsy) = if width <= 0 || height <= 0 {
                        (0, 0, STAGE_WIDTH as i32, STAGE_HEIGHT as i32, 0, 0)
                    } else {
                        (dst_x, dst_y, width, height, src_x, src_y)
                    };
                    self.stage.chara_slots[idx] = Some(CharaSlotState {
                        chara_id,
                        mask_id,
                        dst_x: nx,
                        dst_y: ny,
                        width: nw,
                        height: nh,
                        src_x: nsx,
                        src_y: nsy,
                        visible: true,
                    });
                    self.dirty.mark_chara(idx);
                }
                self.pc += 1;
            }
            OdnCommand::ShowCharactor { slot, .. }
            | OdnCommand::ShowCharactorChange { slot, .. } => {
                let idx = slot as usize;
                if idx < CHARA_SLOT_COUNT {
                    if let Some(ch) = self.stage.chara_slots[idx].as_mut() {
                        ch.visible = true;
                    }
                    self.dirty.mark_chara(idx);
                }
                self.pc += 1;
            }
            OdnCommand::EraseCharactorEx { slot, .. } => {
                let idx = slot as usize;
                if idx < CHARA_SLOT_COUNT {
                    self.stage.chara_slots[idx] = None;
                    self.dirty.mark_chara(idx);
                }
                self.pc += 1;
            }
            OdnCommand::EraseCharaAllEx { .. } => {
                for idx in 0..CHARA_SLOT_COUNT {
                    self.stage.chara_slots[idx] = None;
                    self.dirty.mark_chara(idx);
                }
                self.pc += 1;
            }
            OdnCommand::SetBackGround { bg_id, .. } => {
                self.stage.bg_id = Some(bg_id);
                self.dirty.mark(DirtyFlags::BACKGROUND);
                self.pc += 1;
            }
            OdnCommand::ChangeBackGround { bg_id, .. } => {
                self.stage.bg_id = Some(bg_id);
                self.stage.faded_out = false;
                self.stage.fade_bg_id = None;
                // P0-4: 切换背景时清空旧 screen_effect，杜绝前序 Shake 在 30 处换背景时鬼畜重震
                self.stage.screen_effect = ScreenEffect::None;
                self.dirty
                    .mark(DirtyFlags::BACKGROUND | DirtyFlags::SCREEN_EFFECT);
                self.pc += 1;
            }
            OdnCommand::EffectBackGround {
                bg_id,
                pattern_id,
                speed,
                mode,
            } => {
                self.stage.bg_id = Some(bg_id);
                self.stage.faded_out = false;
                self.stage.fade_bg_id = None;
                self.stage.screen_effect = ScreenEffect::PatternTransition {
                    pattern_id,
                    speed,
                    mode,
                };
                self.dirty
                    .mark(DirtyFlags::BACKGROUND | DirtyFlags::SCREEN_EFFECT);
                self.pc += 1;
            }
            OdnCommand::FadeOUT { bg_id, speed, .. } => {
                self.stage.faded_out = true;
                self.stage.fade_bg_id = Some(bg_id);
                self.stage.screen_effect = ScreenEffect::FadeOut { bg_id, speed };
                self.dirty.mark(DirtyFlags::SCREEN_EFFECT);
                self.pc += 1;
            }
            OdnCommand::FadeIN { speed } => {
                self.stage.faded_out = false;
                self.stage.screen_effect = ScreenEffect::FadeIn { speed };
                self.dirty.mark(DirtyFlags::SCREEN_EFFECT);
                self.pc += 1;
            }
            OdnCommand::EffectFadeOut {
                bg_id,
                pattern_id,
                speed,
                mode,
            } => {
                self.stage.faded_out = true;
                self.stage.fade_bg_id = Some(bg_id);
                self.stage.bg_id = Some(bg_id);
                self.stage.screen_effect = ScreenEffect::PatternTransition {
                    pattern_id,
                    speed,
                    mode,
                };
                self.dirty
                    .mark(DirtyFlags::BACKGROUND | DirtyFlags::SCREEN_EFFECT);
                self.pc += 1;
            }
            OdnCommand::EffectFadeIn {
                pattern_id,
                speed,
                mode,
            } => {
                self.stage.faded_out = false;
                self.stage.screen_effect = ScreenEffect::PatternTransition {
                    pattern_id,
                    speed,
                    mode,
                };
                // P0-4: EffectFadeIn 必须同时标记 DIRTY_BACKGROUND 以触发新画面转场
                self.dirty
                    .mark(DirtyFlags::BACKGROUND | DirtyFlags::SCREEN_EFFECT);
                self.pc += 1;
            }
            OdnCommand::SetEffect {
                kind,
                intensity,
                duration_ms,
            } => {
                self.stage.screen_effect = ScreenEffect::Shake {
                    kind,
                    intensity,
                    duration_ms,
                };
                self.dirty.mark(DirtyFlags::SCREEN_EFFECT);
                self.pc += 1;
            }
            OdnCommand::SetWait { ms } => {
                // P0-4: SetWait 不得覆写 stage.screen_effect，避免冲掉前序 FadeOUT 的颜色与速度
                self.pc += 1;
                return Ok(Some(VmYield::WaitTimer(ms)));
            }
            OdnCommand::SetBGM { bgm_id } => {
                self.stage.bgm_id = Some(bgm_id);
                self.dirty.mark(DirtyFlags::AUDIO_BGM);
                self.pc += 1;
            }
            OdnCommand::StopBGM { .. } => {
                self.stage.bgm_id = None;
                self.dirty.mark(DirtyFlags::AUDIO_BGM);
                self.pc += 1;
            }
            OdnCommand::SetSE { se_id } => {
                self.stage.pending_se_id = Some(se_id);
                self.dirty.mark(DirtyFlags::AUDIO_SE);
                self.pc += 1;
            }
            OdnCommand::StopSE => {
                self.stage.pending_se_id = None;
                self.dirty.mark(DirtyFlags::AUDIO_SE);
                self.pc += 1;
            }
            OdnCommand::LoadBGSE { se_id, slot } => {
                self.stage.loaded_bgse.insert(slot, se_id);
                self.pc += 1;
            }
            OdnCommand::SetBGSE { slot } => {
                if !self.stage.active_bgse_slots.contains(&slot) {
                    self.stage.active_bgse_slots.push(slot);
                }
                self.dirty.mark(DirtyFlags::AUDIO_BGSE);
                self.pc += 1;
            }
            OdnCommand::StopBGSEAll => {
                self.stage.active_bgse_slots.clear();
                self.dirty.mark(DirtyFlags::AUDIO_BGSE);
                self.pc += 1;
            }
            OdnCommand::LoadBGCV {
                pack_path,
                voice_id,
                slot,
            } => {
                self.stage.loaded_bgcv.insert(slot, (pack_path, voice_id));
                self.pc += 1;
            }
            OdnCommand::SetBGCV { slot } => {
                if !self.stage.active_bgcv_slots.contains(&slot) {
                    self.stage.active_bgcv_slots.push(slot);
                }
                self.dirty.mark(DirtyFlags::AUDIO_BGCV);
                self.pc += 1;
            }
            OdnCommand::StopBGCVAll => {
                self.stage.active_bgcv_slots.clear();
                self.dirty.mark(DirtyFlags::AUDIO_BGCV);
                self.pc += 1;
            }
            OdnCommand::SetWindow { .. } | OdnCommand::ShowMessageWindow { .. } => {
                self.stage.window_visible = true;
                self.dirty.mark(DirtyFlags::WINDOW_VISIBILITY);
                self.pc += 1;
            }
            OdnCommand::HideMessageWindow { .. }
            | OdnCommand::EraseWindow { .. }
            | OdnCommand::EraseMessageWindow { .. } => {
                self.stage.window_visible = false;
                self.dirty.mark(DirtyFlags::WINDOW_VISIBILITY);
                self.pc += 1;
            }
            OdnCommand::EraseMessage { .. } => {
                self.stage.message_text.clear();
                self.dirty.mark(DirtyFlags::MESSAGE);
                self.pc += 1;
            }
            OdnCommand::EraseNameWindow { .. } => {
                self.stage.set_name_window(0);
                self.dirty.mark(DirtyFlags::NAME_WINDOW);
                self.pc += 1;
            }
            OdnCommand::SetTitle { title } => {
                self.stage.chapter_title = title;
                self.pc += 1;
            }
            OdnCommand::SetOmake { bank, flag_id } => {
                self.global.unlock_natural_omake(bank, flag_id);
                self.pc += 1;
            }
            OdnCommand::GetOmake { bank, flag_id } => {
                let unlocked = self.global.is_naturally_unlocked(bank, flag_id);
                let nth = if unlocked { 0 } else { 1 };
                let next_pc = self
                    .scripts
                    .get(&self.script_id)
                    .and_then(|s| s.find_nth_label_after(self.pc + 1, nth))
                    .map(|idx| idx + 1)
                    .unwrap_or(self.pc + 1);
                self.pc = next_pc;
            }
            OdnCommand::SetCount { var_id, value } => {
                self.counters.insert(var_id, value);
                self.pc += 1;
            }
            OdnCommand::AddCount { var_id, delta } => {
                *self.counters.entry(var_id).or_insert(0) += delta;
                self.pc += 1;
            }
            OdnCommand::GetCount { var_id, threshold } => {
                let current = self.counters.get(&var_id).copied().unwrap_or(0);
                // 实证：达标跳 #0（第 0 个标签），否则跳 #1（第 1 个标签）
                let target_label = if current >= threshold { 0 } else { 1 };
                let next_pc = self
                    .scripts
                    .get(&self.script_id)
                    .and_then(|s| {
                        s.find_label_after(self.pc + 1, target_label)
                            .or_else(|| s.find_nth_label_after(self.pc + 1, target_label as usize))
                    })
                    .map(|idx| idx + 1)
                    .unwrap_or(self.pc + 1);
                self.pc = next_pc;
            }
            OdnCommand::SetSelectExPlus {
                options,
                omake_flags,
                ..
            } => {
                let cleaned: Vec<String> = options.iter().map(|o| format_message_text(o)).collect();
                let choice = PendingChoice {
                    options: cleaned,
                    omake_flags,
                    is_timed: false,
                    timeout_sec: None,
                };
                self.stage.pending_choice = Some(choice.clone());
                self.dirty.mark(DirtyFlags::CHOICE);
                self.pc += 1;
                return Ok(Some(VmYield::WaitChoice(choice)));
            }
            OdnCommand::SetSelectTM {
                options,
                trailing_nums,
            } => {
                let cleaned: Vec<String> = options.iter().map(|o| format_message_text(o)).collect();
                let timeout_sec = trailing_nums.get(1).copied();
                let omake_flags = trailing_nums
                    .iter()
                    .skip(3)
                    .map(|&v| v.max(0) as u16)
                    .collect();
                let choice = PendingChoice {
                    options: cleaned,
                    omake_flags,
                    is_timed: true,
                    timeout_sec,
                };
                self.stage.pending_choice = Some(choice.clone());
                self.dirty.mark(DirtyFlags::CHOICE);
                self.pc += 1;
                return Ok(Some(VmYield::WaitChoice(choice)));
            }
            OdnCommand::LoadScript { script_id } => {
                if !self.scripts.contains_key(&script_id) {
                    return Err(OdnError::VmRuntime(format!(
                        "LoadScript 目标 scrp{:04} 不存在",
                        script_id
                    )));
                }
                self.script_id = script_id;
                self.pc = 0;
                self.msg_index_in_script = 0;
                self.global.visited_scripts.insert(script_id);
            }
            OdnCommand::LoadSysScript { sysm_id } => {
                self.pc += 1;
                return Ok(Some(VmYield::EndingReached { sysm_id }));
            }
            OdnCommand::CpStart { .. } => {
                self.pc += 1;
            }
            OdnCommand::CpEnd { cp_id } => {
                self.pc += 1;
                if self.memory_mode_cp == Some(cp_id) {
                    if !self.memory_followup_branches.is_empty() {
                        let pending = std::mem::take(&mut self.memory_followup_branches);
                        let avail: Vec<MemoryFollowupBranch> = pending
                            .into_iter()
                            .filter(|b| self.global.is_gallery_or_memory_visible(0, b.flag_id))
                            .collect();
                        if avail.len() >= 2 {
                            let choice = PendingChoice {
                                options: avail.iter().map(|b| b.label.clone()).collect(),
                                omake_flags: Vec::new(),
                                is_timed: false,
                                timeout_sec: None,
                            };
                            self.memory_pending_choice_branches = avail;
                            self.stage.pending_choice = Some(choice.clone());
                            self.dirty.mark(DirtyFlags::CHOICE);
                            return Ok(Some(VmYield::WaitChoice(choice)));
                        } else if let Some(single) = avail.first() {
                            self.enter_memory_followup_branch(single)?;
                            return Ok(None);
                        }
                    }
                    self.memory_mode_cp = None;
                    return Ok(Some(VmYield::MemoryEnded { cp_id }));
                }
            }
            OdnCommand::SetMode { .. }
            | OdnCommand::StopScreen
            | OdnCommand::EraseScreen
            | OdnCommand::SetBuffer { .. } => {
                // 系统缓冲/模式切换原语，在纯主线 VM 中安全推进
                self.pc += 1;
            }
        }
        Ok(None)
    }

    /// 切入 3 合 1 回想后续子分支（如第 27 格 `sysm0227` 的 `sysm0229`/`sysm0230`）。
    fn enter_memory_followup_branch(&mut self, branch: &MemoryFollowupBranch) -> OdnResult<()> {
        let scrp = self.scripts.get(&branch.script_id).ok_or_else(|| {
            OdnError::VmRuntime(format!("回想子分支脚本 scrp{:04} 不存在", branch.script_id))
        })?;
        self.script_id = branch.script_id;
        self.pc = scrp.find_cp_start(branch.cp_id).map(|p| p + 1).unwrap_or(0);
        self.memory_mode_cp = Some(branch.cp_id);
        self.msg_index_in_script = 0;
        self.current_checkpoint = None;
        // P1-5: 切入子分支时清除主段残留立绘、屏幕特效与遮罩
        for idx in 0..CHARA_SLOT_COUNT {
            self.stage.chara_slots[idx] = None;
        }
        self.stage.screen_effect = ScreenEffect::None;
        self.stage.faded_out = false;
        self.stage.fade_bg_id = None;
        self.stage.set_name_window(0);
        self.stage.message_text.clear();
        for &(se_id, slot) in &branch.preload_bgse {
            self.stage.loaded_bgse.insert(slot, se_id);
        }
        for (pack, vid, slot) in &branch.preload_bgcv {
            self.stage.loaded_bgcv.insert(*slot, (pack.clone(), *vid));
        }
        self.dirty = DirtyFlags(DirtyFlags::ALL);
        Ok(())
    }
}
