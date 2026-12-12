//! VALKYRIA ODN 纯文本主线剧情脚本（`data03.odn`）解析器与全 53 指令 AST。
//!
//! 实证语法规则：
//! - 只有 `%` 开头的指令行是可执行语句；无 `%` 前缀的行（注释 `//`、中文/日文台本注记 `【...】`、
//!   `√scrpXXXX` 文件头以及被开发组注释禁用的无 `%` 指令）均按注释跳过；
//! - 分支标签：`#0`、`#1`、`#2`、`#3`、`#4`；
//! - 脚本结束符：`$` 或 `$EOF`；
//! - 行尾容错：解析到与 `(` 配对的 `)` 即止，忽略后续 `;` 与任意无 `//` 备注（实证有 7 行此类写法）。

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::error::{OdnError, OdnResult};
use crate::text::TextDecoder;
use crate::vfs::GameVfs;

/// 主线剧情 `data03.odn` 全部 53 种确定性指令枚举（零未知指令兜底）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum OdnCommand {
    /// `%SetNameWindow(name_id, mode)`
    SetNameWindow { name_id: u32, mode: i32 },
    /// `%MoveAll(wait_flag)`：提交当前画面与对白并等待玩家点击推进。
    MoveAll { wait_flag: i32 },
    /// `%SetMessage(text, r, g, b)`
    SetMessage { text: String, r: u8, g: u8, b: u8 },
    /// `%SetCVEx(voice_id, bank)`
    SetCVEx { voice_id: u32, bank: u8 },
    /// `%ChangeCharactorEx(chara_id, mask_id, dst_x, dst_y, w, h, src_x, src_y, slot)`
    ChangeCharactorEx {
        chara_id: u32,
        mask_id: u32,
        dst_x: i32,
        dst_y: i32,
        width: i32,
        height: i32,
        src_x: i32,
        src_y: i32,
        slot: u8,
    },
    /// `%ShowCharactorChange(a, b, c, d, e, slot)`
    ShowCharactorChange {
        args: [i32; 5],
        slot: u8,
    },
    /// `%SetSE(se_id)`
    SetSE { se_id: u32 },
    /// `%SetBGCV(slot)`
    SetBGCV { slot: u32 },
    /// `%StopBGCVAll()`
    StopBGCVAll,
    /// `%ChangeBackGround(bg_id, effect_type, param)`
    ChangeBackGround {
        bg_id: u32,
        effect_type: i32,
        param: i32,
    },
    /// `%SetOmake(bank, flag_id)`
    SetOmake { bank: u8, flag_id: u16 },
    /// `%LoadScript(script_id)`
    LoadScript { script_id: u32 },
    /// `%SetCharactorEx(chara_id, mask_id, dst_x, dst_y, w, h, src_x, src_y, slot)`
    SetCharactorEx {
        chara_id: u32,
        mask_id: u32,
        dst_x: i32,
        dst_y: i32,
        width: i32,
        height: i32,
        src_x: i32,
        src_y: i32,
        slot: u8,
    },
    /// `%ShowCharactor(a, b, c, d, e, slot)`
    ShowCharactor {
        args: [i32; 5],
        slot: u8,
    },
    /// `%EraseMessage(effect)`
    EraseMessage { effect: i32 },
    /// `%EraseNameWindow(effect)`
    EraseNameWindow { effect: i32 },
    /// `%EraseWindow(effect)`
    EraseWindow { effect: i32 },
    /// `%StopCV()`
    StopCV,
    /// `%StopBGM(fade_mode)`
    StopBGM { fade_mode: i32 },
    /// `%SetBGM(bgm_id)`
    SetBGM { bgm_id: u32 },
    /// `%EraseCharaAllEx(effect)`
    EraseCharaAllEx { effect: i32 },
    /// `%SetWait(ms)`
    SetWait { ms: u32 },
    /// `%FadeOUT(bg_id, speed, mode, [extra])`
    FadeOUT {
        bg_id: u32,
        speed: i32,
        mode: i32,
        extra: Option<i32>,
    },
    /// `%FadeIN(speed)`
    FadeIN { speed: i32 },
    /// `%HideMessageWindow(effect)`
    HideMessageWindow { effect: i32 },
    /// `%ShowMessageWindow(effect)`
    ShowMessageWindow { effect: i32 },
    /// `%SetBGSE(slot)`
    SetBGSE { slot: u32 },
    /// `%StopBGSEAll()`
    StopBGSEAll,
    /// `%LoadBGCV(pack_path, voice_id, slot)`
    LoadBGCV {
        pack_path: String,
        voice_id: u32,
        slot: u32,
    },
    /// `%SetEffect(kind, intensity, duration_ms)`（如震屏/闪白）
    SetEffect {
        kind: i32,
        intensity: i32,
        duration_ms: u32,
    },
    /// `%EffectBackGround(bg_id, pattern_id, speed, mode)`
    EffectBackGround {
        bg_id: u32,
        pattern_id: u32,
        speed: i32,
        mode: i32,
    },
    /// `%SetTitle(title)`
    SetTitle { title: String },
    /// `%CP_Start(cp_id)`（回想模式起止标记）
    CpStart { cp_id: u32 },
    /// `%CP_End(cp_id)`
    CpEnd { cp_id: u32 },
    /// `%EraseCharactorEx(effect, slot)`
    EraseCharactorEx { effect: i32, slot: u8 },
    /// `%SetSelectEx+(opt1, opt2, ..., mode, sub_mode, [flag_ids...])`
    SetSelectExPlus {
        options: Vec<String>,
        mode: i32,
        sub_mode: i32,
        omake_flags: Vec<u16>,
    },
    /// `%AddCount(var_id, delta)`
    AddCount { var_id: u32, delta: i32 },
    /// `%StopSE()`
    StopSE,
    /// `%GetCount(var_id, threshold)`：若 `count[var_id] >= threshold` 跳 `#0`，否则跳 `#1`
    GetCount { var_id: u32, threshold: i32 },
    /// `%SetBackGround(bg_id, param)`
    SetBackGround { bg_id: u32, param: i32 },
    /// `%SetMode(mode)`
    SetMode { mode: i32 },
    /// `%LoadBGSE(se_id, slot)`
    LoadBGSE { se_id: u32, slot: u32 },
    /// `%SetWindow(style, speed)`
    SetWindow { style: i32, speed: i32 },
    /// `%EffectFadeOut(bg_id, pattern_id, speed, mode)`
    EffectFadeOut {
        bg_id: u32,
        pattern_id: u32,
        speed: i32,
        mode: i32,
    },
    /// `%EffectFadeIn(pattern_id, speed, mode)`
    EffectFadeIn {
        pattern_id: u32,
        speed: i32,
        mode: i32,
    },
    /// `%EraseMessageWindow(effect)`
    EraseMessageWindow { effect: i32 },
    /// `%LoadSysScript(sysm_id)`（如 `0031` 触发 Staff 结局并返回标题）
    LoadSysScript { sysm_id: u32 },
    /// `%StopScreen()`
    StopScreen,
    /// `%EraseScreen()`
    EraseScreen,
    /// `%SetBuffer(buf_id)`
    SetBuffer { buf_id: u32 },
    /// `%GetOmake(bank, flag_id)`：检查解锁位并跳转到后续分支标签
    GetOmake { bank: u8, flag_id: u16 },
    /// `%SetCount(var_id, value)`
    SetCount { var_id: u32, value: i32 },
    /// `%SetSelectTM(opt1, opt2, ..., mode, timeout, flag_bank, flag1, flag2)`
    SetSelectTM {
        options: Vec<String>,
        trailing_nums: Vec<i32>,
    },
}

impl OdnCommand {
    /// 返回标准指令名称（用于全覆盖统计与审计）。
    pub fn opcode_name(&self) -> &'static str {
        match self {
            Self::SetNameWindow { .. } => "SetNameWindow",
            Self::MoveAll { .. } => "MoveAll",
            Self::SetMessage { .. } => "SetMessage",
            Self::SetCVEx { .. } => "SetCVEx",
            Self::ChangeCharactorEx { .. } => "ChangeCharactorEx",
            Self::ShowCharactorChange { .. } => "ShowCharactorChange",
            Self::SetSE { .. } => "SetSE",
            Self::SetBGCV { .. } => "SetBGCV",
            Self::StopBGCVAll => "StopBGCVAll",
            Self::ChangeBackGround { .. } => "ChangeBackGround",
            Self::SetOmake { .. } => "SetOmake",
            Self::LoadScript { .. } => "LoadScript",
            Self::SetCharactorEx { .. } => "SetCharactorEx",
            Self::ShowCharactor { .. } => "ShowCharactor",
            Self::EraseMessage { .. } => "EraseMessage",
            Self::EraseNameWindow { .. } => "EraseNameWindow",
            Self::EraseWindow { .. } => "EraseWindow",
            Self::StopCV => "StopCV",
            Self::StopBGM { .. } => "StopBGM",
            Self::SetBGM { .. } => "SetBGM",
            Self::EraseCharaAllEx { .. } => "EraseCharaAllEx",
            Self::SetWait { .. } => "SetWait",
            Self::FadeOUT { .. } => "FadeOUT",
            Self::FadeIN { .. } => "FadeIN",
            Self::HideMessageWindow { .. } => "HideMessageWindow",
            Self::ShowMessageWindow { .. } => "ShowMessageWindow",
            Self::SetBGSE { .. } => "SetBGSE",
            Self::StopBGSEAll => "StopBGSEAll",
            Self::LoadBGCV { .. } => "LoadBGCV",
            Self::SetEffect { .. } => "SetEffect",
            Self::EffectBackGround { .. } => "EffectBackGround",
            Self::SetTitle { .. } => "SetTitle",
            Self::CpStart { .. } => "CP_Start",
            Self::CpEnd { .. } => "CP_End",
            Self::EraseCharactorEx { .. } => "EraseCharactorEx",
            Self::SetSelectExPlus { .. } => "SetSelectEx+",
            Self::AddCount { .. } => "AddCount",
            Self::StopSE => "StopSE",
            Self::GetCount { .. } => "GetCount",
            Self::SetBackGround { .. } => "SetBackGround",
            Self::SetMode { .. } => "SetMode",
            Self::LoadBGSE { .. } => "LoadBGSE",
            Self::SetWindow { .. } => "SetWindow",
            Self::EffectFadeOut { .. } => "EffectFadeOut",
            Self::EffectFadeIn { .. } => "EffectFadeIn",
            Self::EraseMessageWindow { .. } => "EraseMessageWindow",
            Self::LoadSysScript { .. } => "LoadSysScript",
            Self::StopScreen => "StopScreen",
            Self::EraseScreen => "EraseScreen",
            Self::SetBuffer { .. } => "SetBuffer",
            Self::GetOmake { .. } => "GetOmake",
            Self::SetCount { .. } => "SetCount",
            Self::SetSelectTM { .. } => "SetSelectTM",
        }
    }
}

/// 脚本语句节点（指令 / 分支标签 / 终止符）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScriptItem {
    /// 可执行 `%` 指令。
    Command { line: usize, cmd: OdnCommand },
    /// 分支标签（如 `#0`、`#1`、`#2`）。
    Label { line: usize, id: i32 },
    /// 脚本终止符 `$` / `$EOF`。
    End { line: usize },
}

/// 解析完成的单篇主线剧情脚本。
#[derive(Debug, Clone)]
pub struct ParsedScript {
    /// 脚本条目名（如 `scrp0010`）。
    pub name: String,
    /// 脚本数字编号（如 `10`）。
    pub script_id: u32,
    /// 线性语句序列。
    pub items: Vec<ScriptItem>,
    /// 本脚本内 `SetMessage` 总数。
    pub message_count: usize,
}

impl ParsedScript {
    /// 解析解码后的脚本文本。
    pub fn parse(name: &str, script_id: u32, text: &str) -> OdnResult<Self> {
        let mut items = Vec::new();
        let mut message_count = 0usize;

        for (idx, raw_line) in text.lines().enumerate() {
            let line_no = idx + 1;
            let trimmed = raw_line.trim();
            if trimmed.is_empty() || trimmed.starts_with("//") {
                continue;
            }
            if trimmed.starts_with('$') {
                items.push(ScriptItem::End { line: line_no });
                continue;
            }
            if let Some(rest) = trimmed.strip_prefix('#') {
                let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
                if !digits.is_empty() {
                    if let Ok(id) = digits.parse::<i32>() {
                        items.push(ScriptItem::Label { line: line_no, id });
                        continue;
                    }
                }
                continue;
            }
            if let Some(after_pct) = trimmed.strip_prefix('%') {
                let cmd = parse_percent_command(name, line_no, after_pct)?;
                if matches!(cmd, OdnCommand::SetMessage { .. }) {
                    message_count += 1;
                }
                items.push(ScriptItem::Command { line: line_no, cmd });
            }
        }

        Ok(Self {
            name: name.to_string(),
            script_id,
            items,
            message_count,
        })
    }

    /// 查找从 `from_pc` 向后最近的指定 `#label_id` 所在下标。
    pub fn find_label_after(&self, from_pc: usize, label_id: i32) -> Option<usize> {
        for (i, item) in self.items.iter().enumerate().skip(from_pc) {
            if matches!(item, ScriptItem::Label { id, .. } if *id == label_id) {
                return Some(i);
            }
        }
        None
    }

    /// 查找从 `from_pc` 向后按顺序出现的第 `nth`（0-based）个分支标签下标（兼容 `#0/#1` 与 `#1/#2` 混用）。
    pub fn find_nth_label_after(&self, from_pc: usize, nth: usize) -> Option<usize> {
        let mut seen = 0usize;
        for (i, item) in self.items.iter().enumerate().skip(from_pc) {
            if matches!(item, ScriptItem::Label { .. }) {
                if seen == nth {
                    return Some(i);
                }
                seen += 1;
            }
        }
        None
    }

    /// 查找 `%CP_Start(cp_id)` 所在指令下标（用于回想模式直跳）。
    pub fn find_cp_start(&self, target_cp: u32) -> Option<usize> {
        self.items.iter().position(|it| {
            matches!(
                it,
                ScriptItem::Command {
                    cmd: OdnCommand::CpStart { cp_id },
                    ..
                } if *cp_id == target_cp
            )
        })
    }
}

/// 词法参数值。
#[derive(Debug, Clone)]
enum ArgVal {
    Str(String),
    Int(i32),
}

impl ArgVal {
    fn as_i32(&self, script: &str, line: usize, cmd: &str) -> OdnResult<i32> {
        match self {
            ArgVal::Int(v) => Ok(*v),
            ArgVal::Str(s) => s.trim().parse::<i32>().map_err(|_| OdnError::ScriptParse {
                script: script.to_string(),
                line,
                detail: format!("{} 期望整数参数，实际为 {:?}", cmd, s),
            }),
        }
    }

    fn as_u32(&self, script: &str, line: usize, cmd: &str) -> OdnResult<u32> {
        let v = self.as_i32(script, line, cmd)?;
        u32::try_from(v).map_err(|_| OdnError::ScriptParse {
            script: script.to_string(),
            line,
            detail: format!("{} 期望非负整数，实际为 {}", cmd, v),
        })
    }

    fn as_str(&self, script: &str, line: usize, cmd: &str) -> OdnResult<String> {
        match self {
            ArgVal::Str(s) => Ok(s.clone()),
            ArgVal::Int(v) => Err(OdnError::ScriptParse {
                script: script.to_string(),
                line,
                detail: format!("{} 期望字符串参数，实际为整数 {}", cmd, v),
            }),
        }
    }
}

fn parse_percent_command(script: &str, line: usize, after_pct: &str) -> OdnResult<OdnCommand> {
    let open_paren = after_pct.find('(').ok_or_else(|| OdnError::ScriptParse {
        script: script.to_string(),
        line,
        detail: format!("指令缺少 '(': %{}", after_pct),
    })?;
    let cmd_name = after_pct[..open_paren].trim();
    let rest = &after_pct[open_paren + 1..];

    // 扫描到与 '(' 配对的 ')'（尊重双引号内文字，忽略 ')' 之后的 ';' 与任意备注）
    let mut in_quotes = false;
    let mut close_idx = None;
    for (i, ch) in rest.char_indices() {
        match ch {
            '"' => in_quotes = !in_quotes,
            ')' if !in_quotes => {
                close_idx = Some(i);
                break;
            }
            _ => {}
        }
    }
    let close_paren = close_idx.ok_or_else(|| OdnError::ScriptParse {
        script: script.to_string(),
        line,
        detail: format!("指令 %{} 缺少配对 ')'", cmd_name),
    })?;

    let args_str = &rest[..close_paren];
    let args = parse_arg_list(script, line, cmd_name, args_str)?;

    let check_len = |expected: usize| -> OdnResult<()> {
        if args.len() != expected {
            return Err(OdnError::ScriptParse {
                script: script.to_string(),
                line,
                detail: format!(
                    "指令 %{} 参数个数不匹配: 期望 {}，实际 {}",
                    cmd_name,
                    expected,
                    args.len()
                ),
            });
        }
        Ok(())
    };

    let cmd = match cmd_name {
        "SetNameWindow" => {
            check_len(2)?;
            OdnCommand::SetNameWindow {
                name_id: args[0].as_u32(script, line, cmd_name)?,
                mode: args[1].as_i32(script, line, cmd_name)?,
            }
        }
        "MoveAll" => {
            check_len(1)?;
            OdnCommand::MoveAll {
                wait_flag: args[0].as_i32(script, line, cmd_name)?,
            }
        }
        "SetMessage" => {
            check_len(4)?;
            OdnCommand::SetMessage {
                text: args[0].as_str(script, line, cmd_name)?,
                r: args[1].as_i32(script, line, cmd_name)?.clamp(0, 255) as u8,
                g: args[2].as_i32(script, line, cmd_name)?.clamp(0, 255) as u8,
                b: args[3].as_i32(script, line, cmd_name)?.clamp(0, 255) as u8,
            }
        }
        "SetCVEx" => {
            check_len(2)?;
            OdnCommand::SetCVEx {
                voice_id: args[0].as_u32(script, line, cmd_name)?,
                bank: args[1].as_u32(script, line, cmd_name)? as u8,
            }
        }
        "ChangeCharactorEx" => {
            check_len(9)?;
            OdnCommand::ChangeCharactorEx {
                chara_id: args[0].as_u32(script, line, cmd_name)?,
                mask_id: args[1].as_u32(script, line, cmd_name)?,
                dst_x: args[2].as_i32(script, line, cmd_name)?,
                dst_y: args[3].as_i32(script, line, cmd_name)?,
                width: args[4].as_i32(script, line, cmd_name)?,
                height: args[5].as_i32(script, line, cmd_name)?,
                src_x: args[6].as_i32(script, line, cmd_name)?,
                src_y: args[7].as_i32(script, line, cmd_name)?,
                slot: args[8].as_u32(script, line, cmd_name)? as u8,
            }
        }
        "ShowCharactorChange" => {
            check_len(6)?;
            OdnCommand::ShowCharactorChange {
                args: [
                    args[0].as_i32(script, line, cmd_name)?,
                    args[1].as_i32(script, line, cmd_name)?,
                    args[2].as_i32(script, line, cmd_name)?,
                    args[3].as_i32(script, line, cmd_name)?,
                    args[4].as_i32(script, line, cmd_name)?,
                ],
                slot: args[5].as_u32(script, line, cmd_name)? as u8,
            }
        }
        "SetSE" => {
            check_len(1)?;
            OdnCommand::SetSE {
                se_id: args[0].as_u32(script, line, cmd_name)?,
            }
        }
        "SetBGCV" => {
            check_len(1)?;
            OdnCommand::SetBGCV {
                slot: args[0].as_u32(script, line, cmd_name)?,
            }
        }
        "StopBGCVAll" => {
            check_len(0)?;
            OdnCommand::StopBGCVAll
        }
        "ChangeBackGround" => {
            check_len(3)?;
            OdnCommand::ChangeBackGround {
                bg_id: args[0].as_u32(script, line, cmd_name)?,
                effect_type: args[1].as_i32(script, line, cmd_name)?,
                param: args[2].as_i32(script, line, cmd_name)?,
            }
        }
        "SetOmake" => {
            check_len(2)?;
            OdnCommand::SetOmake {
                bank: args[0].as_u32(script, line, cmd_name)? as u8,
                flag_id: args[1].as_u32(script, line, cmd_name)? as u16,
            }
        }
        "LoadScript" => {
            check_len(1)?;
            OdnCommand::LoadScript {
                script_id: args[0].as_u32(script, line, cmd_name)?,
            }
        }
        "SetCharactorEx" => {
            check_len(9)?;
            OdnCommand::SetCharactorEx {
                chara_id: args[0].as_u32(script, line, cmd_name)?,
                mask_id: args[1].as_u32(script, line, cmd_name)?,
                dst_x: args[2].as_i32(script, line, cmd_name)?,
                dst_y: args[3].as_i32(script, line, cmd_name)?,
                width: args[4].as_i32(script, line, cmd_name)?,
                height: args[5].as_i32(script, line, cmd_name)?,
                src_x: args[6].as_i32(script, line, cmd_name)?,
                src_y: args[7].as_i32(script, line, cmd_name)?,
                slot: args[8].as_u32(script, line, cmd_name)? as u8,
            }
        }
        "ShowCharactor" => {
            check_len(6)?;
            OdnCommand::ShowCharactor {
                args: [
                    args[0].as_i32(script, line, cmd_name)?,
                    args[1].as_i32(script, line, cmd_name)?,
                    args[2].as_i32(script, line, cmd_name)?,
                    args[3].as_i32(script, line, cmd_name)?,
                    args[4].as_i32(script, line, cmd_name)?,
                ],
                slot: args[5].as_u32(script, line, cmd_name)? as u8,
            }
        }
        "EraseMessage" => {
            check_len(1)?;
            OdnCommand::EraseMessage {
                effect: args[0].as_i32(script, line, cmd_name)?,
            }
        }
        "EraseNameWindow" => {
            check_len(1)?;
            OdnCommand::EraseNameWindow {
                effect: args[0].as_i32(script, line, cmd_name)?,
            }
        }
        "EraseWindow" => {
            check_len(1)?;
            OdnCommand::EraseWindow {
                effect: args[0].as_i32(script, line, cmd_name)?,
            }
        }
        "StopCV" => {
            check_len(0)?;
            OdnCommand::StopCV
        }
        "StopBGM" => {
            check_len(1)?;
            OdnCommand::StopBGM {
                fade_mode: args[0].as_i32(script, line, cmd_name)?,
            }
        }
        "SetBGM" => {
            check_len(1)?;
            OdnCommand::SetBGM {
                bgm_id: args[0].as_u32(script, line, cmd_name)?,
            }
        }
        "EraseCharaAllEx" => {
            check_len(1)?;
            OdnCommand::EraseCharaAllEx {
                effect: args[0].as_i32(script, line, cmd_name)?,
            }
        }
        "SetWait" => {
            check_len(1)?;
            OdnCommand::SetWait {
                ms: args[0].as_u32(script, line, cmd_name)?,
            }
        }
        "FadeOUT" => {
            if args.len() != 3 && args.len() != 4 {
                return Err(OdnError::ScriptParse {
                    script: script.to_string(),
                    line,
                    detail: format!("FadeOUT 期望 3 或 4 个参数，实际 {}", args.len()),
                });
            }
            OdnCommand::FadeOUT {
                bg_id: args[0].as_u32(script, line, cmd_name)?,
                speed: args[1].as_i32(script, line, cmd_name)?,
                mode: args[2].as_i32(script, line, cmd_name)?,
                extra: if args.len() == 4 {
                    Some(args[3].as_i32(script, line, cmd_name)?)
                } else {
                    None
                },
            }
        }
        "FadeIN" => {
            check_len(1)?;
            OdnCommand::FadeIN {
                speed: args[0].as_i32(script, line, cmd_name)?,
            }
        }
        "HideMessageWindow" => {
            check_len(1)?;
            OdnCommand::HideMessageWindow {
                effect: args[0].as_i32(script, line, cmd_name)?,
            }
        }
        "ShowMessageWindow" => {
            check_len(1)?;
            OdnCommand::ShowMessageWindow {
                effect: args[0].as_i32(script, line, cmd_name)?,
            }
        }
        "SetBGSE" => {
            check_len(1)?;
            OdnCommand::SetBGSE {
                slot: args[0].as_u32(script, line, cmd_name)?,
            }
        }
        "StopBGSEAll" => {
            check_len(0)?;
            OdnCommand::StopBGSEAll
        }
        "LoadBGCV" => {
            check_len(3)?;
            OdnCommand::LoadBGCV {
                pack_path: args[0].as_str(script, line, cmd_name)?,
                voice_id: args[1].as_u32(script, line, cmd_name)?,
                slot: args[2].as_u32(script, line, cmd_name)?,
            }
        }
        "SetEffect" => {
            check_len(3)?;
            OdnCommand::SetEffect {
                kind: args[0].as_i32(script, line, cmd_name)?,
                intensity: args[1].as_i32(script, line, cmd_name)?,
                duration_ms: args[2].as_u32(script, line, cmd_name)?,
            }
        }
        "EffectBackGround" => {
            check_len(4)?;
            OdnCommand::EffectBackGround {
                bg_id: args[0].as_u32(script, line, cmd_name)?,
                pattern_id: args[1].as_u32(script, line, cmd_name)?,
                speed: args[2].as_i32(script, line, cmd_name)?,
                mode: args[3].as_i32(script, line, cmd_name)?,
            }
        }
        "SetTitle" => {
            check_len(1)?;
            OdnCommand::SetTitle {
                title: args[0].as_str(script, line, cmd_name)?,
            }
        }
        "CP_Start" => {
            check_len(1)?;
            OdnCommand::CpStart {
                cp_id: args[0].as_u32(script, line, cmd_name)?,
            }
        }
        "CP_End" => {
            check_len(1)?;
            OdnCommand::CpEnd {
                cp_id: args[0].as_u32(script, line, cmd_name)?,
            }
        }
        "EraseCharactorEx" => {
            check_len(2)?;
            OdnCommand::EraseCharactorEx {
                effect: args[0].as_i32(script, line, cmd_name)?,
                slot: args[1].as_u32(script, line, cmd_name)? as u8,
            }
        }
        "SetSelectEx+" => {
            let mut options = Vec::new();
            let mut nums = Vec::new();
            for a in &args {
                match a {
                    ArgVal::Str(s) => options.push(s.clone()),
                    ArgVal::Int(n) => nums.push(*n),
                }
            }
            if options.is_empty() || nums.len() < 2 {
                return Err(OdnError::ScriptParse {
                    script: script.to_string(),
                    line,
                    detail: format!("SetSelectEx+ 缺少选项文本或控制参数: {:?}", args),
                });
            }
            let mode = nums[0];
            let sub_mode = nums[1];
            let omake_flags = nums[2..].iter().map(|&v| v.max(0) as u16).collect();
            OdnCommand::SetSelectExPlus {
                options,
                mode,
                sub_mode,
                omake_flags,
            }
        }
        "AddCount" => {
            check_len(2)?;
            OdnCommand::AddCount {
                var_id: args[0].as_u32(script, line, cmd_name)?,
                delta: args[1].as_i32(script, line, cmd_name)?,
            }
        }
        "StopSE" => {
            check_len(0)?;
            OdnCommand::StopSE
        }
        "GetCount" => {
            check_len(2)?;
            OdnCommand::GetCount {
                var_id: args[0].as_u32(script, line, cmd_name)?,
                threshold: args[1].as_i32(script, line, cmd_name)?,
            }
        }
        "SetBackGround" => {
            check_len(2)?;
            OdnCommand::SetBackGround {
                bg_id: args[0].as_u32(script, line, cmd_name)?,
                param: args[1].as_i32(script, line, cmd_name)?,
            }
        }
        "SetMode" => {
            check_len(1)?;
            OdnCommand::SetMode {
                mode: args[0].as_i32(script, line, cmd_name)?,
            }
        }
        "LoadBGSE" => {
            check_len(2)?;
            OdnCommand::LoadBGSE {
                se_id: args[0].as_u32(script, line, cmd_name)?,
                slot: args[1].as_u32(script, line, cmd_name)?,
            }
        }
        "SetWindow" => {
            check_len(2)?;
            OdnCommand::SetWindow {
                style: args[0].as_i32(script, line, cmd_name)?,
                speed: args[1].as_i32(script, line, cmd_name)?,
            }
        }
        "EffectFadeOut" => {
            check_len(4)?;
            OdnCommand::EffectFadeOut {
                bg_id: args[0].as_u32(script, line, cmd_name)?,
                pattern_id: args[1].as_u32(script, line, cmd_name)?,
                speed: args[2].as_i32(script, line, cmd_name)?,
                mode: args[3].as_i32(script, line, cmd_name)?,
            }
        }
        "EffectFadeIn" => {
            check_len(3)?;
            OdnCommand::EffectFadeIn {
                pattern_id: args[0].as_u32(script, line, cmd_name)?,
                speed: args[1].as_i32(script, line, cmd_name)?,
                mode: args[2].as_i32(script, line, cmd_name)?,
            }
        }
        "EraseMessageWindow" => {
            check_len(1)?;
            OdnCommand::EraseMessageWindow {
                effect: args[0].as_i32(script, line, cmd_name)?,
            }
        }
        "LoadSysScript" => {
            check_len(1)?;
            OdnCommand::LoadSysScript {
                sysm_id: args[0].as_u32(script, line, cmd_name)?,
            }
        }
        "StopScreen" => {
            check_len(0)?;
            OdnCommand::StopScreen
        }
        "EraseScreen" => {
            check_len(0)?;
            OdnCommand::EraseScreen
        }
        "SetBuffer" => {
            check_len(1)?;
            OdnCommand::SetBuffer {
                buf_id: args[0].as_u32(script, line, cmd_name)?,
            }
        }
        "GetOmake" => {
            check_len(2)?;
            OdnCommand::GetOmake {
                bank: args[0].as_u32(script, line, cmd_name)? as u8,
                flag_id: args[1].as_u32(script, line, cmd_name)? as u16,
            }
        }
        "SetCount" => {
            check_len(2)?;
            OdnCommand::SetCount {
                var_id: args[0].as_u32(script, line, cmd_name)?,
                value: args[1].as_i32(script, line, cmd_name)?,
            }
        }
        "SetSelectTM" => {
            let mut options = Vec::new();
            let mut trailing_nums = Vec::new();
            for a in &args {
                match a {
                    ArgVal::Str(s) => options.push(s.clone()),
                    ArgVal::Int(n) => trailing_nums.push(*n),
                }
            }
            OdnCommand::SetSelectTM {
                options,
                trailing_nums,
            }
        }
        unknown => {
            return Err(OdnError::ScriptParse {
                script: script.to_string(),
                line,
                detail: format!("发现未知主线指令: %{}", unknown),
            });
        }
    };

    Ok(cmd)
}

fn parse_arg_list(
    script: &str,
    line: usize,
    cmd_name: &str,
    args_str: &str,
) -> OdnResult<Vec<ArgVal>> {
    let trimmed = args_str.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut is_str = false;

    for ch in trimmed.chars() {
        if in_quotes {
            if ch == '"' {
                in_quotes = false;
            } else {
                cur.push(ch);
            }
            continue;
        }
        match ch {
            '"' => {
                in_quotes = true;
                is_str = true;
            }
            ',' => {
                push_arg(&mut out, &cur, is_str, script, line, cmd_name)?;
                cur.clear();
                is_str = false;
            }
            _ => cur.push(ch),
        }
    }
    push_arg(&mut out, &cur, is_str, script, line, cmd_name)?;
    Ok(out)
}

fn push_arg(
    out: &mut Vec<ArgVal>,
    cur: &str,
    is_str: bool,
    script: &str,
    line: usize,
    cmd_name: &str,
) -> OdnResult<()> {
    if is_str {
        out.push(ArgVal::Str(cur.to_string()));
        return Ok(());
    }
    let t = cur.trim();
    if t.is_empty() {
        return Ok(());
    }
    let v = t.parse::<i32>().map_err(|_| OdnError::ScriptParse {
        script: script.to_string(),
        line,
        detail: format!("指令 %{} 无法解析整数参数: {:?}", cmd_name, t),
    })?;
    out.push(ArgVal::Int(v));
    Ok(())
}

/// 全部 300 篇 `data03.odn` 脚本静态审计报告。
#[derive(Debug, Clone, Default)]
pub struct ScriptAuditReport {
    /// 已解析脚本总数（实证 300）。
    pub script_count: usize,
    /// 总指令条数。
    pub command_count: usize,
    /// 总对白条数（实证 9,274）。
    pub message_count: usize,
    /// 命中的独立指令种类集合（实证 53）。
    pub unique_opcodes: BTreeSet<&'static str>,
    /// 各指令频次表。
    pub opcode_counts: BTreeMap<&'static str, usize>,
}

/// 解析 `data03.odn` 全部 300 篇主线剧情并返回审计报告与映射表。
pub fn load_and_audit_all_scripts(
    vfs: &GameVfs,
    decoder: &TextDecoder,
) -> OdnResult<(BTreeMap<u32, ParsedScript>, ScriptAuditReport)> {
    let mut scripts = BTreeMap::new();
    let mut report = ScriptAuditReport::default();

    for (idx, entry) in vfs.scrp_pack.entries().iter().enumerate() {
        let raw = vfs.scrp_pack.get_bytes_by_index(idx)?;
        let text = decoder.decode_cp932(raw);
        let script_id = entry
            .name
            .trim_start_matches(|c: char| !c.is_ascii_digit())
            .parse::<u32>()
            .unwrap_or(idx as u32);

        let parsed = ParsedScript::parse(&entry.name, script_id, &text)?;
        report.script_count += 1;
        report.message_count += parsed.message_count;
        for item in &parsed.items {
            if let ScriptItem::Command { cmd, .. } = item {
                let op = cmd.opcode_name();
                report.command_count += 1;
                report.unique_opcodes.insert(op);
                *report.opcode_counts.entry(op).or_insert(0) += 1;
            }
        }
        scripts.insert(script_id, parsed);
    }

    Ok((scripts, report))
}
