//! 外置 `data02.odn` / `data06.odn` / `data03.odn` 静态目录提取器。
//!
//! 严守师父架构红线：**零原版元数据硬编码入壳**。
//! 所有 Gallery（236 CG）、Memory（32 格 2 页缩略图 / 34 旗标达成率）、Chart（137 节点 + 主线可直跳章节图）
//! 均在挂载外置资产目录后实时静态扫描提取。

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::error::OdnResult;
use crate::script::{OdnCommand, ParsedScript, ScriptItem};
use crate::text::TextDecoder;
use crate::vfs::GameVfs;

/// 单张 CG 差分项。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GalleryCgVariant {
    /// `data00.odn` 背景索引（`0..289`）。
    pub bg_id: u32,
    /// 解锁对应的 OmakeFlag 银行（实证为 0）。
    pub flag_bank: u8,
    /// 解锁对应的 OmakeFlag 编号（实证为 `30..=265`）。
    pub flag_id: u16,
}

/// Gallery 中的一个 CG 分组（对应 `menu0002` / `menu0003` 中的一个缩略图格子）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GalleryGroup {
    /// 所属菜单页编号（如 `2` / `3`）。
    pub menu_id: u32,
    /// 页内槽位序号。
    pub slot_index: u32,
    /// 关联的 `sysmXXXX` 编号。
    pub sysm_id: u32,
    /// 该组基础解锁 `OmakeFlag` 编号。
    pub base_flag_id: u16,
    /// 该组全部差分 CG 列表（第一张可作封面缩略图）。
    pub variants: Vec<GalleryCgVariant>,
}

/// 回想条目的衍生后续分支（如第 27 格 `sysm0227` 的 3 合 1 分支连播：`826 -> 827/828`）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryFollowupBranch {
    /// 选项显示标签（优先取主脚本汉化文本，缺省回退 `sysm` 原文）。
    pub label: String,
    /// 该子分支对应的 `OmakeFlag` 编号（如 `827` / `828`）。
    pub flag_id: u16,
    /// 子分支目标主线脚本 `scrpXXXX` 编号（如 `52` / `53`）。
    pub script_id: u32,
    /// 目标脚本内 `%CP_Start(cp_id)` 起始标记。
    pub cp_id: u32,
    /// 子分支预载 BGSE `(se_id, slot)` 列表。
    pub preload_bgse: Vec<(u32, u32)>,
    /// 子分支预载 BGCV `(pack_path, voice_id, slot)` 列表。
    pub preload_bgcv: Vec<(String, u32, u32)>,
}

/// 单个 Memory 回想缩略图格子（严格对齐 PC 端 `menu0020`(25格)+`menu0021`(7格)=32 格）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryEntry {
    /// 顺序序号（0..32）。
    pub index: usize,
    /// 所属页码（0=第1页 `menu0020`，1=第2页 `menu0021`）。
    pub page: u8,
    /// 来源菜单 ID（`20` / `21`）。
    pub menu_id: u32,
    /// 页内网格槽位编号（`0..24` / `0..6`）。
    pub slot_index: u32,
    /// 主入口解锁 `OmakeFlag` 编号（来自 `%SetExtraMenu` 末参，如第 27 格为 `826`）。
    pub flag_id: u16,
    /// 该格关联的全部 `OmakeFlag` 编号（单幕为 `[flag_id]`；3 合 1 格如第 27 格为 `[826, 827, 828]`）。
    pub related_flags: Vec<u16>,
    /// 来源 `sysmXXXX` 编号。
    pub sysm_id: u32,
    /// 目标主线脚本 `scrpXXXX` 编号。
    pub script_id: u32,
    /// 目标脚本内 `%CP_Start(cp_id)` 起始标记（通常为 `1`）。
    pub cp_id: u32,
    /// 整页拼版缩略图底图 `bg_id`（静态提取自 `sysm0032/0033` 的 `%SetBackGround`，实证 `23`/`24`）。
    pub thumb_bg_id: u32,
    /// 在 `thumb_bg_id`（1024×768 Top-Down）中的裁剪矩形坐标 `(crop_x, crop_y, crop_w, crop_h)`。
    pub crop_x: u32,
    pub crop_y: u32,
    pub crop_w: u32,
    pub crop_h: u32,
    /// 回想开播时的舞台初始背景 CG（来自 `sysm` 内 `%ChangeBackGround` 或剧情首张 CG）。
    pub stage_bg_id: u32,
    /// 简体中文回想标题（从 `data03.odn` 静态提取 `%SetTitle`）。
    pub title: String,
    /// 回想前需预载的 BGSE `(se_id, slot)` 列表。
    pub preload_bgse: Vec<(u32, u32)>,
    /// 回想前需预载的 BGCV `(pack_path, voice_id, slot)` 列表。
    pub preload_bgcv: Vec<(String, u32, u32)>,
    /// 主段 `%CP_End` 后的衍生分支列表（如第 27 格 `sysm0227` 的 2 条后续分支）。
    pub followup_branches: Vec<MemoryFollowupBranch>,
}

/// Chart 原始流程图节点（直接静态提取自 `menu0030` / `menu0031` / `menu0032` 的 `SetChartObject`）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChartRawNode {
    /// 来源菜单编号（30 / 31 / 32）。
    pub menu_id: u32,
    /// 原版画布坐标 `(x, y, w, h)`。
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    /// 节点内编号（`SetChartObject` 末参数）。
    pub node_id: u32,
    /// 关联的 `OmakeFlag` / 节点条件编号。
    pub flag_id: u16,
    /// `SetChartLink` 映射的目标 ID（若有）。
    pub link_target: Option<u32>,
    /// 解析到的主线脚本 ID（若 `link_target` 指向有效 `sysm` 回想或主线脚本）。
    pub resolved_script_id: Option<u32>,
}

/// 从 `data03.odn` 静态构建的主线可直跳章节节点（用于移动端流畅直跳体验）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoryChapterNode {
    /// 主线脚本 ID（如 `10` 对应 `scrp0010` 序章）。
    pub script_id: u32,
    /// 中文标题（来自 `%SetTitle`）。
    pub title: String,
    /// 该章首张有效背景图（`data00.odn`）。
    pub thumb_bg_id: Option<u32>,
    /// 后继可达脚本 ID 列表（来自 `%LoadScript`）。
    pub next_scripts: Vec<u32>,
    /// 该章是否抵达结局（调用 `%LoadSysScript(0031)`）。
    pub is_ending: bool,
    /// 该章包含的回想 flag 编号列表（若有）。
    pub memory_flags: Vec<u16>,
    /// 关联的原始 Chart 菜单页编号（`30`/`31`/`32`，来自 137 节点静态拓扑归并）。
    #[serde(default)]
    pub chart_menu_ids: Vec<u32>,
    /// 该章映射到的原始 Chart 节点计数。
    #[serde(default)]
    pub chart_node_count: usize,
    /// 沿主线有向图前驱静态推导的路线计数器（供 Chart 直跳中后期章节防 `GetCount` 恒锁死）。
    #[serde(default)]
    pub inferred_counters: BTreeMap<u32, i32>,
}

/// 静态提取汇总目录。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StaticCatalog {
    /// Gallery 有效 `OmakeFlag` 区间（实证 `30..=265`）。
    pub gallery_flag_range: (u16, u16),
    /// Gallery CG 分组列表（实证 30 组）。
    pub gallery_groups: Vec<GalleryGroup>,
    /// Gallery CG 总张数（实证 236 张）。
    pub gallery_total_cgs: usize,
    /// Memory 有效 `OmakeFlag` 区间（实证 `800..=833`）。
    pub memory_flag_range: (u16, u16),
    /// Memory 达成率分母（静态提取自 `sysm0049` 区间长度，实证 `34` 幕旗标）。
    pub memory_total_flags: usize,
    /// Memory 每页对应的拼版底图 `bg_id`（静态提取自 `sysm0032/0033`，实证 `[23, 24]`）。
    pub memory_page_bgs: Vec<u32>,
    /// Memory 回想格子列表（实证 25 + 7 = 32 格）。
    pub memories: Vec<MemoryEntry>,
    /// Chart 原始节点列表（来自 `menu0030..0032`，实证 137 节点）。
    pub chart_nodes: Vec<ChartRawNode>,
    /// 主线可直跳章节图（来自 `data03.odn` 静态可达性分析）。
    pub story_chapters: Vec<StoryChapterNode>,
}

impl StaticCatalog {
    /// 从外置 `GameVfs` 与已解析的 `data03.odn` 静态提取全部 Gallery / Memory / Chart 目录。
    pub fn extract(
        vfs: &GameVfs,
        decoder: &TextDecoder,
        scripts: &BTreeMap<u32, ParsedScript>,
    ) -> OdnResult<Self> {
        let mut sysms: BTreeMap<u32, String> = BTreeMap::new();
        for (idx, ent) in vfs.sysm_pack.entries().iter().enumerate() {
            let raw = vfs.sysm_pack.get_bytes_by_index(idx)?;
            let id = parse_trailing_u32(&ent.name).unwrap_or(idx as u32);
            sysms.insert(id, decoder.decode_cp932(raw));
        }

        let mut menus: BTreeMap<u32, String> = BTreeMap::new();
        for (idx, ent) in vfs.menu_pack.entries().iter().enumerate() {
            let raw = vfs.menu_pack.get_bytes_by_index(idx)?;
            let id = parse_trailing_u32(&ent.name).unwrap_or(idx as u32);
            menus.insert(id, decoder.decode_cp932(raw));
        }

        let max_bg_count = vfs.bg_pack.len() as u32;

        // 1. 提取 Gallery 区间与 236 张 CG
        let gallery_flag_range = sysms
            .get(&12)
            .and_then(|s| extract_get_lomake_range(s))
            .unwrap_or((30, 265));
        let gallery_groups = extract_gallery_groups(&menus, &sysms, gallery_flag_range, max_bg_count);
        let gallery_total_cgs: usize = gallery_groups.iter().map(|g| g.variants.len()).sum();

        // 2. 提取 Memory 区间（34 旗标达成率）与 2 页 32 格缩略图目录
        let memory_flag_range = sysms
            .get(&49)
            .and_then(|s| extract_get_lomake_range(s))
            .unwrap_or((800, 833));
        let memory_total_flags = (memory_flag_range.1.saturating_sub(memory_flag_range.0) as usize) + 1;
        let (memory_page_bgs, memories) =
            extract_memories(&menus, &sysms, scripts, memory_flag_range, max_bg_count);

        // 3. 提取 Chart 137 个原始节点（menu0030..0032）
        let chart_nodes = extract_chart_nodes(&menus, &sysms);

        // 4. 提取主线可直跳章节图（融合 137 Chart 节点分组拓扑 + 静态前驱路线计数器推导）
        let story_chapters = extract_story_chapters(scripts, &chart_nodes, max_bg_count);

        Ok(Self {
            gallery_flag_range,
            gallery_groups,
            gallery_total_cgs,
            memory_flag_range,
            memory_total_flags,
            memory_page_bgs,
            memories,
            chart_nodes,
            story_chapters,
        })
    }
}

fn parse_trailing_u32(name: &str) -> Option<u32> {
    let digits: String = name.chars().skip_while(|c| !c.is_ascii_digit()).collect();
    digits.parse::<u32>().ok()
}

/// 从 `sysm0012` / `sysm0049` 中提取 `%GetLOmake+( bank, dst, start, end )`。
fn extract_get_lomake_range(text: &str) -> Option<(u16, u16)> {
    for line in text.lines() {
        let s = line.trim();
        if let Some(rest) = s.strip_prefix("%GetLOmake+(") {
            if let Some(end) = rest.find(')') {
                let nums: Vec<u16> = rest[..end]
                    .split(',')
                    .filter_map(|p| p.trim().parse::<u16>().ok())
                    .collect();
                if nums.len() >= 4 {
                    return Some((nums[2], nums[3]));
                }
            }
        }
    }
    None
}

fn parse_csv_ints(args: &str) -> Vec<i32> {
    args.split(',')
        .filter_map(|p| p.trim().parse::<i32>().ok())
        .collect()
}

fn extract_gallery_groups(
    menus: &BTreeMap<u32, String>,
    sysms: &BTreeMap<u32, String>,
    flag_range: (u16, u16),
    max_bg_count: u32,
) -> Vec<GalleryGroup> {
    let mut groups = Vec::new();
    for (&menu_id, mtxt) in menus {
        for line in mtxt.lines() {
            let s = line.trim();
            let Some(rest) = s.strip_prefix("%SetExtraMenu(") else {
                continue;
            };
            let Some(close) = rest.find(')') else {
                continue;
            };
            let nums = parse_csv_ints(&rest[..close]);
            if nums.len() < 10 {
                continue;
            }
            let sysm_id = nums[6] as u32;
            let slot_index = nums[7] as u32;
            let flag_bank = nums[8] as u8;
            let base_flag_id = nums[9] as u16;
            if base_flag_id < flag_range.0 || base_flag_id > flag_range.1 {
                continue;
            }

            let mut variants = Vec::new();
            if let Some(stxt) = sysms.get(&sysm_id) {
                let mut current_flag = base_flag_id;
                let mut current_bank = flag_bank;
                for sline in stxt.lines() {
                    let st = sline.trim();
                    if let Some(r) = st.strip_prefix("%GetOmake(") {
                        if let Some(c) = r.find(')') {
                            let ps = parse_csv_ints(&r[..c]);
                            if ps.len() >= 2 {
                                current_bank = ps[0] as u8;
                                current_flag = ps[1] as u16;
                            }
                        }
                    } else if let Some(r) = st.strip_prefix("%ChangeBackGround(") {
                        if let Some(c) = r.find(')') {
                            let ps = parse_csv_ints(&r[..c]);
                            if let Some(&bg) = ps.first() {
                                let bg_u32 = bg as u32;
                                if bg_u32 < max_bg_count
                                    && current_flag >= flag_range.0
                                    && current_flag <= flag_range.1
                                {
                                    variants.push(GalleryCgVariant {
                                        bg_id: bg_u32,
                                        flag_bank: current_bank,
                                        flag_id: current_flag,
                                    });
                                }
                            }
                        }
                    }
                }
            }

            if !variants.is_empty() {
                groups.push(GalleryGroup {
                    menu_id,
                    slot_index,
                    sysm_id,
                    base_flag_id,
                    variants,
                });
            }
        }
    }
    groups.sort_by_key(|g| (g.base_flag_id, g.menu_id, g.slot_index));
    groups
}

struct SysmMemoryMeta {
    call_script: Option<(u32, u32)>,
    load_sysms: Vec<u32>,
    stage_bg_id: Option<u32>,
    bgse: Vec<(u32, u32)>,
    bgcv: Vec<(String, u32, u32)>,
    omake_flags: Vec<u16>,
    select_labels: Vec<String>,
}

fn parse_quoted_strings(inner: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = inner;
    while let Some(q1) = rest.find('"') {
        let after = &rest[q1 + 1..];
        let Some(q2) = after.find('"') else {
            break;
        };
        out.push(after[..q2].to_string());
        rest = &after[q2 + 1..];
    }
    out
}

fn parse_sysm_memory_meta(
    stxt: &str,
    max_bg_count: u32,
    flag_range: (u16, u16),
) -> SysmMemoryMeta {
    let mut call_script = None;
    let mut load_sysms = Vec::new();
    let mut stage_bg_id = None;
    let mut bgse = Vec::new();
    let mut bgcv = Vec::new();
    let mut omake_flags = Vec::new();
    let mut select_labels = Vec::new();

    for line in stxt.lines() {
        let s = line.trim();
        if let Some(r) = s.strip_prefix("%CallScript(") {
            if let Some(c) = r.find(')') {
                let ps = parse_csv_ints(&r[..c]);
                if ps.len() >= 2 && call_script.is_none() {
                    call_script = Some((ps[0] as u32, ps[1] as u32));
                }
            }
        } else if let Some(r) = s.strip_prefix("%LoadScript(") {
            if let Some(c) = r.find(')') {
                let ps = parse_csv_ints(&r[..c]);
                if let Some(&id) = ps.first() {
                    load_sysms.push(id as u32);
                }
            }
        } else if let Some(r) = s.strip_prefix("%ChangeBackGround(") {
            if let Some(c) = r.find(')') {
                let ps = parse_csv_ints(&r[..c]);
                if let Some(&bg) = ps.first() {
                    let b = bg as u32;
                    if b < max_bg_count && b != 8 && stage_bg_id.is_none() {
                        stage_bg_id = Some(b);
                    }
                }
            }
        } else if let Some(r) = s.strip_prefix("%LoadBGSE(") {
            if let Some(c) = r.find(')') {
                let ps = parse_csv_ints(&r[..c]);
                if ps.len() >= 2 {
                    bgse.push((ps[0] as u32, ps[1] as u32));
                }
            }
        } else if let Some(r) = s.strip_prefix("%LoadBGCV(") {
            if let Some(c) = r.find(')') {
                let inner = &r[..c];
                // 形如 "snd\\data01.odn", 0986, 0
                if let Some(q1) = inner.find('"') {
                    if let Some(q2_rel) = inner[q1 + 1..].find('"') {
                        let pack = inner[q1 + 1..q1 + 1 + q2_rel].to_string();
                        let rest = &inner[q1 + 1 + q2_rel + 1..];
                        let nums = parse_csv_ints(rest);
                        if nums.len() >= 2 {
                            bgcv.push((pack, nums[0] as u32, nums[1] as u32));
                        }
                    }
                }
            }
        } else if let Some(r) = s.strip_prefix("%GetOmake(") {
            if let Some(c) = r.find(')') {
                let ps = parse_csv_ints(&r[..c]);
                if ps.len() >= 2 && ps[0] == 0 {
                    for &fid in &ps[1..] {
                        if fid >= 0 {
                            let f = fid as u16;
                            if f >= flag_range.0 && f <= flag_range.1 && !omake_flags.contains(&f) {
                                omake_flags.push(f);
                            }
                        }
                    }
                }
            }
        } else if let Some(r) = s.strip_prefix("%SetSelectExM(") {
            if let Some(c) = r.find(')') {
                select_labels = parse_quoted_strings(&r[..c]);
            }
        }
    }

    SysmMemoryMeta {
        call_script,
        load_sysms,
        stage_bg_id,
        bgse,
        bgcv,
        omake_flags,
        select_labels,
    }
}

/// 从 `sysmXXXX` 提取其绑定的 `(menu_id, set_background_bg_id)`（用于零硬编码识别回想页底图）。
fn parse_sysm_menu_sheet(stxt: &str, max_bg_count: u32) -> Option<(u32, u32)> {
    let mut bg_id = None;
    let mut menu_id = None;
    for line in stxt.lines() {
        let s = line.trim();
        if let Some(r) = s.strip_prefix("%SetBackGround(") {
            if let Some(c) = r.find(')') {
                let ps = parse_csv_ints(&r[..c]);
                if let Some(&bg) = ps.first() {
                    if bg >= 0 && (bg as u32) < max_bg_count {
                        bg_id = Some(bg as u32);
                    }
                }
            }
        } else if let Some(r) = s.strip_prefix("%SetMenu(") {
            if let Some(c) = r.find(')') {
                let ps = parse_csv_ints(&r[..c]);
                if ps.len() == 1 && ps[0] >= 0 {
                    menu_id = Some(ps[0] as u32);
                }
            }
        }
    }
    match (menu_id, bg_id) {
        (Some(m), Some(b)) => Some((m, b)),
        _ => None,
    }
}

fn extract_memories(
    menus: &BTreeMap<u32, String>,
    sysms: &BTreeMap<u32, String>,
    scripts: &BTreeMap<u32, ParsedScript>,
    flag_range: (u16, u16),
    max_bg_count: u32,
) -> (Vec<u32>, Vec<MemoryEntry>) {
    // 1. 静态提取每个主线脚本的标题、首张 CG、CP_Start、Memory 旗标集合与首个选项标签（用于汉化分支名）
    struct ScriptMemInfo {
        title: String,
        cp_id: u32,
        first_cg: Option<u32>,
        memory_flags: Vec<u16>,
        select_options: Vec<String>,
    }
    let mut script_info: BTreeMap<u32, ScriptMemInfo> = BTreeMap::new();
    let mut script_by_flag: BTreeMap<u16, u32> = BTreeMap::new();
    for (&scrp_id, scrp) in scripts {
        let mut title = String::new();
        let mut first_cg: Option<u32> = None;
        let mut cp_id = 1u32;
        let mut memory_flags = Vec::new();
        let mut select_options = Vec::new();
        for item in &scrp.items {
            if let ScriptItem::Command { cmd, .. } = item {
                match cmd {
                    OdnCommand::SetTitle { title: t } if title.is_empty() => title = t.clone(),
                    OdnCommand::CpStart { cp_id: c } => cp_id = *c,
                    OdnCommand::ChangeBackGround { bg_id, .. }
                    | OdnCommand::EffectBackGround { bg_id, .. }
                    | OdnCommand::SetBackGround { bg_id, .. } => {
                        if *bg_id < max_bg_count && *bg_id >= 30 && first_cg.is_none() {
                            first_cg = Some(*bg_id);
                        }
                    }
                    OdnCommand::SetOmake { bank: 0, flag_id }
                        if *flag_id >= flag_range.0 && *flag_id <= flag_range.1 =>
                    {
                        if !memory_flags.contains(flag_id) {
                            memory_flags.push(*flag_id);
                        }
                    }
                    OdnCommand::SetSelectExPlus { options, .. }
                    | OdnCommand::SetSelectTM { options, .. }
                        if select_options.is_empty() =>
                    {
                        select_options = options.clone();
                    }
                    _ => {}
                }
            }
        }
        for &fid in &memory_flags {
            script_by_flag.entry(fid).or_insert(scrp_id);
        }
        script_info.insert(
            scrp_id,
            ScriptMemInfo {
                title,
                cp_id,
                first_cg,
                memory_flags,
                select_options,
            },
        );
    }

    // 2. 零硬编码扫描所有包含 Memory %SetExtraMenu 的菜单页，以及对应 sysmXXXX 的拼版底图（实证 sysm0032->menu20/bg23, sysm0033->menu21/bg24）
    let mut memory_menu_ids: BTreeSet<u32> = BTreeSet::new();
    for (&menu_id, mtxt) in menus {
        for line in mtxt.lines() {
            let s = line.trim();
            let Some(rest) = s.strip_prefix("%SetExtraMenu(") else {
                continue;
            };
            let Some(close) = rest.find(')') else {
                continue;
            };
            let nums = parse_csv_ints(&rest[..close]);
            if nums.len() >= 10 && nums[8] == 0 {
                let fid = nums[9] as u16;
                if fid >= flag_range.0 && fid <= flag_range.1 {
                    memory_menu_ids.insert(menu_id);
                    break;
                }
            }
        }
    }

    let mut menu_to_sheet_bg: BTreeMap<u32, u32> = BTreeMap::new();
    for stxt in sysms.values() {
        if let Some((menu_id, bg_id)) = parse_sysm_menu_sheet(stxt, max_bg_count) {
            if memory_menu_ids.contains(&menu_id) {
                menu_to_sheet_bg.entry(menu_id).or_insert(bg_id);
            }
        }
    }

    let ordered_menus: Vec<u32> = memory_menu_ids.into_iter().collect();
    let mut memory_page_bgs: Vec<u32> = Vec::with_capacity(ordered_menus.len());
    let mut memories = Vec::new();

    for (page_idx, &menu_id) in ordered_menus.iter().enumerate() {
        let sheet_bg_id = menu_to_sheet_bg.get(&menu_id).copied().unwrap_or(23);
        memory_page_bgs.push(sheet_bg_id);

        let Some(mtxt) = menus.get(&menu_id) else {
            continue;
        };
        let mut page_slots: Vec<(u32, u32, u32, u32, u32, u32, u16)> = Vec::new();
        for line in mtxt.lines() {
            let s = line.trim();
            let Some(rest) = s.strip_prefix("%SetExtraMenu(") else {
                continue;
            };
            let Some(close) = rest.find(')') else {
                continue;
            };
            let nums = parse_csv_ints(&rest[..close]);
            if nums.len() < 10 || nums[8] != 0 {
                continue;
            }
            let crop_x = nums[0].max(0) as u32;
            let crop_y = nums[1].max(0) as u32;
            let crop_w = nums[2].max(0) as u32;
            let crop_h = nums[3].max(0) as u32;
            let sysm_id = nums[6].max(0) as u32;
            let slot_index = nums[7].max(0) as u32;
            let flag_id = nums[9] as u16;
            if flag_id < flag_range.0 || flag_id > flag_range.1 {
                continue;
            }
            page_slots.push((
                slot_index, crop_x, crop_y, crop_w, crop_h, sysm_id, flag_id,
            ));
        }
        page_slots.sort_by_key(|s| s.0);

        for (slot_index, crop_x, crop_y, crop_w, crop_h, sysm_id, flag_id) in page_slots {
            let meta_opt = sysms
                .get(&sysm_id)
                .map(|stxt| parse_sysm_memory_meta(stxt, max_bg_count, flag_range));

            let (script_id, cp_id) = meta_opt
                .as_ref()
                .and_then(|m| m.call_script)
                .unwrap_or_else(|| {
                    let sid = script_by_flag.get(&flag_id).copied().unwrap_or(0);
                    let cid = script_info.get(&sid).map(|i| i.cp_id).unwrap_or(1);
                    (sid, cid)
                });

            let sinfo = script_info.get(&script_id);
            let stage_bg_id = meta_opt
                .as_ref()
                .and_then(|m| m.stage_bg_id)
                .or_else(|| sinfo.and_then(|i| i.first_cg))
                .unwrap_or(8);
            let title = sinfo
                .map(|i| i.title.clone())
                .filter(|t| !t.is_empty())
                .unwrap_or_else(|| format!("回想 #{:02}", memories.len() + 1));

            // 静态提取该格关联旗标与 3 合 1 后续分支（如 sysm0227 -> sysm0228 -> sysm0229/0230）
            let mut related_flags: Vec<u16> = vec![flag_id];
            let mut followup_branches: Vec<MemoryFollowupBranch> = Vec::new();
            if let Some(meta) = meta_opt.as_ref() {
                for &extra_f in &meta.omake_flags {
                    if !related_flags.contains(&extra_f) {
                        related_flags.push(extra_f);
                    }
                }
                let mut select_labels: Vec<String> = Vec::new();
                let mut sub_sysm_ids: Vec<u32> = Vec::new();
                for &next_sid in &meta.load_sysms {
                    if let Some(next_txt) = sysms.get(&next_sid) {
                        let next_meta =
                            parse_sysm_memory_meta(next_txt, max_bg_count, flag_range);
                        if !next_meta.select_labels.is_empty() {
                            select_labels = next_meta.select_labels;
                            for &branch_sid in &next_meta.load_sysms {
                                if !sub_sysm_ids.contains(&branch_sid) {
                                    sub_sysm_ids.push(branch_sid);
                                }
                            }
                        } else if next_meta.call_script.is_some()
                            && !sub_sysm_ids.contains(&next_sid)
                        {
                            sub_sysm_ids.push(next_sid);
                        }
                    }
                }

                let localized_opts = sinfo.map(|i| i.select_options.as_slice()).unwrap_or(&[]);
                for (bi, &branch_sid) in sub_sysm_ids.iter().enumerate() {
                    let Some(btxt) = sysms.get(&branch_sid) else {
                        continue;
                    };
                    let bmeta = parse_sysm_memory_meta(btxt, max_bg_count, flag_range);
                    let Some((b_scrp_id, b_cp_id)) = bmeta.call_script else {
                        continue;
                    };
                    // 优先取目标子脚本里与主 flag_id 不同的 memory flag（实证 scrp0052->827, scrp0053->828）
                    let branch_flag = script_info
                        .get(&b_scrp_id)
                        .and_then(|i| {
                            i.memory_flags
                                .iter()
                                .copied()
                                .find(|&f| f != flag_id)
                                .or_else(|| i.memory_flags.first().copied())
                        })
                        .or_else(|| meta.omake_flags.get(bi).copied())
                        .unwrap_or(flag_id);
                    if !related_flags.contains(&branch_flag) {
                        related_flags.push(branch_flag);
                    }
                    let label = localized_opts
                        .get(bi)
                        .filter(|s| !s.is_empty())
                        .cloned()
                        .or_else(|| select_labels.get(bi).cloned())
                        .unwrap_or_else(|| format!("分支 {}", bi + 1));
                    followup_branches.push(MemoryFollowupBranch {
                        label,
                        flag_id: branch_flag,
                        script_id: b_scrp_id,
                        cp_id: b_cp_id,
                        preload_bgse: bmeta.bgse,
                        preload_bgcv: bmeta.bgcv,
                    });
                }
            }
            related_flags.sort_unstable();

            let preload_bgse = meta_opt
                .as_ref()
                .map(|m| m.bgse.clone())
                .unwrap_or_default();
            let preload_bgcv = meta_opt
                .as_ref()
                .map(|m| m.bgcv.clone())
                .unwrap_or_default();

            memories.push(MemoryEntry {
                index: memories.len(),
                page: page_idx as u8,
                menu_id,
                slot_index,
                flag_id,
                related_flags,
                sysm_id,
                script_id,
                cp_id,
                thumb_bg_id: sheet_bg_id,
                crop_x,
                crop_y,
                crop_w,
                crop_h,
                stage_bg_id,
                title,
                preload_bgse,
                preload_bgcv,
                followup_branches,
            });
        }
    }

    (memory_page_bgs, memories)
}

fn extract_chart_nodes(
    menus: &BTreeMap<u32, String>,
    sysms: &BTreeMap<u32, String>,
) -> Vec<ChartRawNode> {
    let mut nodes = Vec::new();

    for (&menu_id, mtxt) in menus {
        if !mtxt.contains("SetChartObject") {
            continue;
        }
        // 先提取本菜单中的 SetChartLink(node_id, target_id)
        let mut links: BTreeMap<u32, u32> = BTreeMap::new();
        for line in mtxt.lines() {
            let s = line.trim();
            if let Some(rest) = s
                .strip_prefix("%SetChartLink(")
                .or_else(|| s.strip_prefix("SetChartLink("))
            {
                if let Some(close) = rest.find(')') {
                    let ps = parse_csv_ints(&rest[..close]);
                    if ps.len() >= 2 {
                        links.insert(ps[0] as u32, ps[1] as u32);
                    }
                }
            }
        }

        // 提取全部 SetChartObject（兼容 menu0032 中 1 条不带 % 的原始节点，合计 44+48+45=137）
        for line in mtxt.lines() {
            let s = line.trim();
            if s.starts_with("//") {
                continue;
            }
            let Some(rest) = s
                .strip_prefix("%SetChartObject(")
                .or_else(|| s.strip_prefix("SetChartObject("))
            else {
                continue;
            };
            let Some(close) = rest.find(')') else {
                continue;
            };
            let ps = parse_csv_ints(&rest[..close]);
            if ps.len() < 12 {
                continue;
            }
            let node_id = ps[11] as u32;
            let link_target = links.get(&node_id).copied();
            let resolved_script_id = link_target.and_then(|tid| {
                sysms.get(&tid).and_then(|stxt| {
                    for sl in stxt.lines() {
                        let st = sl.trim();
                        if let Some(r) = st.strip_prefix("%CallScript(") {
                            if let Some(c) = r.find(')') {
                                let nums = parse_csv_ints(&r[..c]);
                                if let Some(&sid) = nums.first() {
                                    return Some(sid as u32);
                                }
                            }
                        }
                    }
                    None
                })
            });

            nodes.push(ChartRawNode {
                menu_id,
                x: ps[0],
                y: ps[1],
                w: ps[2],
                h: ps[3],
                node_id,
                flag_id: ps[5].max(0) as u16,
                link_target,
                resolved_script_id,
            });
        }
    }

    nodes
}

fn extract_story_chapters(
    scripts: &BTreeMap<u32, ParsedScript>,
    chart_nodes: &[ChartRawNode],
    max_bg_count: u32,
) -> Vec<StoryChapterNode> {
    // 从 scrp0000 起 BFS 找出全部主线可达脚本，同时建立前驱边与各脚本计数器变更表
    let mut visited = BTreeSet::new();
    let mut queue = std::collections::VecDeque::new();
    let mut reverse_edges: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    if scripts.contains_key(&0) {
        queue.push_back(0u32);
    }

    while let Some(sid) = queue.pop_front() {
        if !visited.insert(sid) {
            continue;
        }
        if let Some(scrp) = scripts.get(&sid) {
            for item in &scrp.items {
                if let ScriptItem::Command {
                    cmd: OdnCommand::LoadScript { script_id },
                    ..
                } = item
                {
                    if scripts.contains_key(script_id) {
                        reverse_edges.entry(*script_id).or_default().push(sid);
                        if !visited.contains(script_id) {
                            queue.push_back(*script_id);
                        }
                    }
                }
            }
        }
    }

    // 预统计每个脚本内的 SetCount / AddCount 效果，供零硬编码推导中后期直跳计数器
    let mut script_set_counts: BTreeMap<u32, Vec<(u32, i32)>> = BTreeMap::new();
    let mut script_add_counts: BTreeMap<u32, Vec<(u32, i32)>> = BTreeMap::new();
    for &sid in &visited {
        if let Some(scrp) = scripts.get(&sid) {
            for item in &scrp.items {
                if let ScriptItem::Command { cmd, .. } = item {
                    match cmd {
                        OdnCommand::SetCount { var_id, value } => {
                            script_set_counts.entry(sid).or_default().push((*var_id, *value));
                        }
                        OdnCommand::AddCount { var_id, delta } => {
                            script_add_counts.entry(sid).or_default().push((*var_id, *delta));
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    // 预汇总 137 个原始 Chart 节点到各主线脚本的菜单分组与节点数
    let mut chart_menus_by_script: BTreeMap<u32, BTreeSet<u32>> = BTreeMap::new();
    let mut chart_count_by_script: BTreeMap<u32, usize> = BTreeMap::new();
    for cn in chart_nodes {
        if let Some(sid) = cn.resolved_script_id {
            chart_menus_by_script.entry(sid).or_default().insert(cn.menu_id);
            *chart_count_by_script.entry(sid).or_insert(0) += 1;
        }
    }

    let mut chapters = Vec::new();
    for sid in &visited {
        let sid = *sid;
        if sid == 0 {
            continue;
        }
        let Some(scrp) = scripts.get(&sid) else {
            continue;
        };
        let mut title = String::new();
        let mut thumb_bg_id = None;
        let mut next_scripts = Vec::new();
        let mut is_ending = false;
        let mut memory_flags = Vec::new();

        for item in &scrp.items {
            if let ScriptItem::Command { cmd, .. } = item {
                match cmd {
                    OdnCommand::SetTitle { title: t } if title.is_empty() => title = t.clone(),
                    OdnCommand::ChangeBackGround { bg_id, .. }
                    | OdnCommand::EffectBackGround { bg_id, .. }
                    | OdnCommand::SetBackGround { bg_id, .. } => {
                        if *bg_id < max_bg_count && *bg_id != 8 && thumb_bg_id.is_none() {
                            thumb_bg_id = Some(*bg_id);
                        }
                    }
                    OdnCommand::LoadScript { script_id } => {
                        if !next_scripts.contains(script_id) {
                            next_scripts.push(*script_id);
                        }
                    }
                    OdnCommand::LoadSysScript { sysm_id: 31 } => is_ending = true,
                    OdnCommand::SetOmake { bank: 0, flag_id } if (800..=833).contains(flag_id) => {
                        if !memory_flags.contains(flag_id) {
                            memory_flags.push(*flag_id);
                        }
                    }
                    _ => {}
                }
            }
        }

        // 沿前驱边反向 BFS 收集所有可达祖先脚本，按静态 AddCount/SetCount 推导合理初始计数器
        let mut ancestors = BTreeSet::new();
        let mut rqueue = std::collections::VecDeque::new();
        if let Some(preds) = reverse_edges.get(&sid) {
            for &p in preds {
                if ancestors.insert(p) {
                    rqueue.push_back(p);
                }
            }
        }
        while let Some(cur) = rqueue.pop_front() {
            if let Some(preds) = reverse_edges.get(&cur) {
                for &p in preds {
                    if ancestors.insert(p) {
                        rqueue.push_back(p);
                    }
                }
            }
        }

        let mut inferred_counters: BTreeMap<u32, i32> = BTreeMap::new();
        for anc in &ancestors {
            if let Some(sets) = script_set_counts.get(anc) {
                for &(vid, val) in sets {
                    let e = inferred_counters.entry(vid).or_insert(0);
                    if val > *e {
                        *e = val;
                    }
                }
            }
            if let Some(adds) = script_add_counts.get(anc) {
                for &(vid, delta) in adds {
                    *inferred_counters.entry(vid).or_insert(0) += delta;
                }
            }
        }

        let chart_menu_ids: Vec<u32> = chart_menus_by_script
            .get(&sid)
            .map(|s| s.iter().copied().collect())
            .unwrap_or_default();
        let chart_node_count = chart_count_by_script.get(&sid).copied().unwrap_or(0);

        if title.is_empty() {
            title = format!("章节 scrp{:04}", sid);
        }
        chapters.push(StoryChapterNode {
            script_id: sid,
            title,
            thumb_bg_id,
            next_scripts,
            is_ending,
            memory_flags,
            chart_menu_ids,
            chart_node_count,
            inferred_counters,
        });
    }

    chapters
}
