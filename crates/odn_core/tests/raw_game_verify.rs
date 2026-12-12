//! 基于只读原盘 `U:\anti\yz\raw_games\9\game` 的 `odn_core` Batch 1 全链路集成验收套件。
//!
//! 严守只读红线：仅从原盘读取，所有测试存档写入系统临时目录后清理。

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use odn_core::{
    decode_image_uncached, is_valid_ogg, load_and_audit_all_scripts, read_bgcv_ogg, read_bgm_ogg,
    read_voice_ogg, GameVfs, GlobalProgress, ImageCache, ImagePackKind, JsonSaveStore, OdnVm,
    OriginalFlagData, SeAudioCache, StaticCatalog, TextDecoder, VmYield,
    IMAGE_LRU_BACKGROUND_BYTES, IMAGE_LRU_MAX_BYTES, NAME_WINDOW_HEIGHT, NAME_WINDOW_WIDTH,
    SE_LRU_MAX_BYTES, STAGE_HEIGHT, STAGE_WIDTH,
};

fn raw_game_dir() -> PathBuf {
    PathBuf::from(r"U:\anti\yz\raw_games\9\game")
}

fn require_raw_game() -> Option<GameVfs> {
    let dir = raw_game_dir();
    if !dir.exists() {
        eprintln!("跳过实盘测试：未找到 {:?}", dir);
        return None;
    }
    Some(GameVfs::open(&dir).expect("挂载只读 raw_games/9/game 失败"))
}

#[test]
fn verify_vfs_counts_uif_mapping_and_flag_import() {
    let Some(vfs) = require_raw_game() else { return };

    // 1. 核验全部封包条目计数（100% 对齐蓝图实证）
    assert_eq!(vfs.bg_pack.len(), 289, "data00.odn 应为 289 张背景/CG");
    assert_eq!(vfs.chara_pack.len(), 176, "data01.odn 应为 176 张立绘");
    assert_eq!(vfs.sysm_pack.len(), 301, "data02.odn 应为 301 篇系统脚本");
    assert_eq!(vfs.scrp_pack.len(), 300, "data03.odn 应为 300 篇主线脚本");
    assert_eq!(vfs.se_pack.len(), 126, "data04.odn 应为 126 条 SE");
    assert_eq!(vfs.bgm_pack.len(), 19, "data05.odn 应为 19 首 BGM");
    assert_eq!(vfs.menu_pack.len(), 43, "data06.odn 应为 43 篇菜单脚本");
    assert_eq!(vfs.ui_pack.len(), 35, "data07.odn 应为 35 张 UI/特效");
    assert_eq!(vfs.name_pack.len(), 52, "data08.odn 应为 52 张名框");
    assert_eq!(
        vfs.total_voice_count(),
        3540,
        "snd/data00~05.odn 应共 3,540 条语音"
    );

    // 大小写无关路径查询测试
    assert!(vfs.resolve_file("DATA00.ODN").is_some());
    assert!(vfs.resolve_file("SND\\DATA01.ODN").is_some());
    assert!(vfs.resolve_file("UIF_CONFIG.JSON").is_some());

    // 2. 核验 uif_config.json 容错（末尾多余 }）与 897 对映射表
    let decoder = TextDecoder::from_vfs(&vfs).expect("解析 uif_config.json 失败");
    assert_eq!(decoder.substitution_count(), 897, "uif_config 应含 897 对字符映射");

    // 实测 scrp0010 首句中文还原（含 IBM 扩展字 鶴 -> 构、鸙 -> 纯）
    let scrp10_raw = vfs.scrp_pack.get_bytes_by_name("scrp0010").unwrap();
    let scrp10_txt = decoder.decode_cp932(scrp10_raw);
    assert!(
        scrp10_txt.contains("本故事纯属虚构"),
        "scrp0010 未正确还原简体中文 '本故事纯属虚构'"
    );
    assert!(
        scrp10_txt.contains("圣佛瑞斯特瓦尔王国"),
        "scrp0010 未正确还原 '圣佛瑞斯特瓦尔王国'"
    );

    // 3. 核验原版 Flag.odn 只读导入与只读全解锁预览隔离
    let orig_flag = OriginalFlagData::load_optional_from_vfs(&vfs)
        .expect("读取 Flag.odn 失败")
        .expect("应定位到 data/Flag.odn");
    assert_eq!(orig_flag.count_unlocked_in_range(0, 30, 265), 236);
    assert_eq!(orig_flag.count_unlocked_in_range(0, 800, 833), 34);

    // 校验全解锁预览开关绝不污染自然解锁位图
    let mut fresh_global = GlobalProgress::default();
    assert!(!fresh_global.is_naturally_unlocked(0, 30));
    fresh_global.options.unlock_all_preview = true;
    assert!(fresh_global.is_gallery_or_memory_visible(0, 30));
    assert!(
        !fresh_global.is_naturally_unlocked(0, 30),
        "全解锁预览开关严禁污染自然解锁位图"
    );
    fresh_global.options.unlock_all_preview = false;
    assert!(!fresh_global.is_gallery_or_memory_visible(0, 30));

    // 只读导入原版 Flag.odn 后应完整获得 236 CG + 34 Memory 自然解锁
    fresh_global.import_original_flag_readonly(&orig_flag);
    assert!(fresh_global.is_naturally_unlocked(0, 30));
    assert!(fresh_global.is_naturally_unlocked(0, 265));
    assert!(fresh_global.is_naturally_unlocked(0, 800));
    assert!(fresh_global.is_naturally_unlocked(0, 833));
}

#[test]
fn verify_all_300_scripts_audit_static_catalog_and_dry_run() {
    let Some(vfs) = require_raw_game() else { return };
    let decoder = TextDecoder::from_vfs(&vfs).unwrap();

    // 1. 全量 300 篇主线脚本静态解析与 53 指令全覆盖审计（0 未知指令）
    let (scripts, audit) =
        load_and_audit_all_scripts(&vfs, &decoder).expect("全量 300 篇脚本解析失败");
    assert_eq!(audit.script_count, 300, "应解析全部 300 篇主线脚本");
    assert_eq!(audit.message_count, 9274, "应精确统计 9,274 句对白");
    assert_eq!(
        audit.unique_opcodes.len(),
        53,
        "应精确覆盖全部 53 种主线指令，实际: {:?}",
        audit.unique_opcodes
    );

    // 2. 静态目录提取器核验（零硬编码：Gallery 236 CG / Memory 34 回想 / Chart 137 节点）
    let catalog = StaticCatalog::extract(&vfs, &decoder, &scripts).expect("静态目录提取失败");
    assert_eq!(catalog.gallery_flag_range, (30, 265));
    assert_eq!(catalog.gallery_groups.len(), 30, "Gallery 应为 30 组 CG");
    assert_eq!(catalog.gallery_total_cgs, 236, "Gallery 应为 236 张 CG");
    assert_eq!(catalog.memory_flag_range, (800, 833));
    assert_eq!(catalog.memory_total_flags, 34, "Memory 达成率分母应为 34 幕旗标");
    assert_eq!(catalog.memory_page_bgs, vec![23, 24], "Memory 两页拼版底图应为 back0023 / back0024");
    assert_eq!(catalog.memories.len(), 32, "Memory 应为 25+7=32 格缩略图");
    let page0_cnt = catalog.memories.iter().filter(|m| m.page == 0).count();
    let page1_cnt = catalog.memories.iter().filter(|m| m.page == 1).count();
    assert_eq!((page0_cnt, page1_cnt), (25, 7), "Memory 分页应为第1页25格 + 第2页7格");

    // 校验第 27 格 sysm0227 的 3 合 1 分支连播与关联旗标 (826/827/828)
    let mem27 = &catalog.memories[26];
    assert_eq!(mem27.sysm_id, 227);
    assert_eq!(mem27.flag_id, 826);
    assert_eq!(mem27.related_flags, vec![826, 827, 828]);
    assert_eq!(mem27.followup_branches.len(), 2, "第 27 格应含 2 条后续分支");
    assert_eq!(mem27.followup_branches[0].script_id, 52);
    assert_eq!(mem27.followup_branches[1].script_id, 53);

    // 校验全部 32 格裁剪矩形在 back0023 / back0024 Top-Down 坐标下零越界且为 160x120
    let sheet0 = decode_image_uncached(&vfs, ImagePackKind::Background, 23).unwrap();
    let sheet1 = decode_image_uncached(&vfs, ImagePackKind::Background, 24).unwrap();
    for m in &catalog.memories {
        assert_eq!((m.crop_w, m.crop_h), (160, 120));
        let sheet = if m.page == 0 { &sheet0 } else { &sheet1 };
        let tile = sheet
            .crop_rect(m.crop_x, m.crop_y, m.crop_w, m.crop_h)
            .unwrap_or_else(|e| panic!("Memory #{} 裁剪失败: {}", m.index, e));
        assert_eq!((tile.width, tile.height), (160, 120));
    }
    assert_eq!(catalog.chart_nodes.len(), 137, "Chart 应为 137 个原始节点");
    assert!(
        catalog.story_chapters.len() >= 40,
        "主线可达章节图应至少包含 40 章，实际 {}",
        catalog.story_chapters.len()
    );
    assert_eq!(
        catalog.story_chapters.iter().filter(|c| c.is_ending).count(),
        4,
        "主线应检测到 4 个结局章节"
    );

    // 3. 确定性 VM 离线空跑全部 300 篇脚本，断言 0 panic / 0 运行时错误
    let mut vm = OdnVm::new(scripts, GlobalProgress::default());
    let mut total_clicks = 0usize;
    let mut total_choices = 0usize;
    for sid in 0..300u32 {
        let stats = vm
            .dry_run_single_script(sid, 4096)
            .unwrap_or_else(|e| panic!("空跑 scrp{:04} 失败: {}", sid, e));
        total_clicks += stats.clicks;
        total_choices += stats.choices;
    }
    assert!(
        total_clicks >= 9000,
        "全 300 篇空跑应推进超过 9000 次对白点击，实际 {}",
        total_clicks
    );
    assert!(total_choices >= 10, "应覆盖分支选择，实际 {}", total_choices);
}

#[test]
fn verify_vm_save_load_rollback_memory_and_audio_ogg() {
    let Some(vfs) = require_raw_game() else { return };
    let decoder = TextDecoder::from_vfs(&vfs).unwrap();
    let (scripts, _) = load_and_audit_all_scripts(&vfs, &decoder).unwrap();
    let catalog = StaticCatalog::extract(&vfs, &decoder, &scripts).unwrap();

    // 1. 验证全部 SE (126)、BGM (19) 及 Voice 分包抽样均为合法 Ogg Vorbis
    let mut se_cache = SeAudioCache::default();
    for i in 0..vfs.se_pack.len() {
        let bytes = se_cache.get_or_load_se(&vfs, i).expect("读取 SE 失败");
        assert!(is_valid_ogg(bytes));
        assert!(se_cache.current_bytes() <= SE_LRU_MAX_BYTES);
    }
    for i in 0..vfs.bgm_pack.len() {
        let bytes = read_bgm_ogg(&vfs, i).expect("读取 BGM 失败");
        assert!(is_valid_ogg(bytes));
    }
    for bank in 0..6 {
        let pack = vfs.voice_packs[bank].as_ref().expect("缺少语音分包");
        let check_ids = [0, pack.len() / 2, pack.len() - 1];
        for &vid in &check_ids {
            let bytes = read_voice_ogg(&vfs, bank, vid).expect("读取 Voice 失败");
            assert!(is_valid_ogg(bytes));
        }
    }
    let bgcv_sample = read_bgcv_ogg(&vfs, r"snd\data01.odn", 986).expect("读取 BGCV 失败");
    assert!(is_valid_ogg(bgcv_sample));

    // 2. 验证图像同步解码 + <= 48 MiB LRU + 后台压降至 <= 16 MiB
    let mut img_cache = ImageCache::default();
    for bg_id in 0..20usize {
        let img = img_cache
            .get_or_decode(&vfs, ImagePackKind::Background, bg_id)
            .unwrap();
        assert_eq!((img.width, img.height), (STAGE_WIDTH, STAGE_HEIGHT));
        assert!(img_cache.current_bytes() <= IMAGE_LRU_MAX_BYTES);
    }
    assert_eq!(img_cache.current_bytes(), IMAGE_LRU_MAX_BYTES);
    let trimmed = img_cache.trim_for_background();
    assert!(
        trimmed <= IMAGE_LRU_BACKGROUND_BYTES,
        "后台压降后应 <= 16 MiB，实际 {} bytes",
        trimmed
    );

    // 3. 验证 VM 推进、60 步 Rollback 往返与 JSON 存读档往返
    let mut vm = OdnVm::new(scripts, GlobalProgress::default());
    vm.set_rollback_capacity(80);
    vm.start_new_game().unwrap();

    // 推进 65 句对白
    let mut seen_clicks = 0usize;
    while seen_clicks < 65 {
        match vm.step_until_yield().unwrap() {
            VmYield::WaitClick => seen_clicks += 1,
            VmYield::WaitTimer(_) => {}
            VmYield::WaitChoice(_) => vm.choose(0).unwrap(),
            other => panic!("序章推进意外结束: {:?}", other),
        }
    }
    assert!(vm.rollback.len() >= 60, "Rollback 环应记录 >= 60 步");

    // 存盘测试（写入独立临时目录）
    let tmp_dir = std::env::temp_dir().join("celcia_ios_batch1_test_saves");
    let _ = std::fs::remove_dir_all(&tmp_dir);
    let store = JsonSaveStore::new(&tmp_dir).unwrap();
    let snap_saved = vm.to_save_slot("2026-12-12T15:00:00Z");
    store.save_slot(0, &snap_saved).unwrap();
    store.save_quick(&snap_saved).unwrap();
    store.save_global(&vm.global).unwrap();

    let saved_script = vm.current_script_id();
    let saved_pc = vm.current_pc();
    let saved_msg = vm.stage.message_text.clone();
    let saved_bg = vm.stage.bg_id;

    // 连续回滚 15 步，确认状态退回
    for _ in 0..15 {
        assert!(vm.rollback_step());
    }
    assert_ne!(vm.current_pc(), saved_pc);

    // 从 JSON 槽位读档还原，确认 100% 精确一致
    let loaded = store.load_slot(0).unwrap().expect("存档应存在");
    vm.load_save_slot(&loaded).unwrap();
    assert_eq!(vm.current_script_id(), saved_script);
    assert_eq!(vm.current_pc(), saved_pc);
    assert_eq!(vm.stage.message_text, saved_msg);
    assert_eq!(vm.stage.bg_id, saved_bg);
    assert!(store.load_quick().unwrap().is_some());

    // 4. 验证回想模式播放直跳 CP_Start 并正常命中 CP_End 返回 MemoryEnded（含第 27 格 3 合 1 分支连播）
    let first_mem = &catalog.memories[0];
    vm.start_memory(first_mem).unwrap();
    assert_eq!(vm.stage.bg_id, Some(first_mem.stage_bg_id));
    let mut mem_ended = false;
    for _ in 0..2000 {
        match vm.step_until_yield().unwrap() {
            VmYield::MemoryEnded { cp_id } => {
                assert_eq!(cp_id, first_mem.cp_id);
                mem_ended = true;
                break;
            }
            VmYield::WaitClick | VmYield::WaitTimer(_) => {}
            VmYield::WaitChoice(_) => vm.choose(0).unwrap(),
            other => panic!("回想播放未按预期命中 CP_End: {:?}", other),
        }
    }
    assert!(mem_ended, "第 1 格回想应正常播完返回 MemoryEnded");

    // 验证第 27 格 sysm0227 在全解锁预览下触发 3 合 1 分支选择并顺利播完子分支
    vm.global.options.unlock_all_preview = true;
    let mem27 = &catalog.memories[26];
    vm.start_memory(mem27).unwrap();
    let mut saw_branch_choice = false;
    let mut mem27_ended = false;
    for _ in 0..3000 {
        match vm.step_until_yield().unwrap() {
            VmYield::WaitChoice(ch) => {
                assert_eq!(ch.options.len(), 2, "第 27 格 3 合 1 应弹出 2 个分支选项");
                saw_branch_choice = true;
                vm.choose(0).unwrap();
            }
            VmYield::MemoryEnded { .. } => {
                mem27_ended = true;
                break;
            }
            VmYield::WaitClick | VmYield::WaitTimer(_) => {}
            other => panic!("第 27 格回想播放出异常: {:?}", other),
        }
    }
    assert!(saw_branch_choice && mem27_ended, "第 27 格应触发分支选择并播完返回 MemoryEnded");
    vm.global.options.unlock_all_preview = false;

    // 5. 验证 scrp0010 三人同屏立绘几何参数精确透传与旧存档缺省回退 (0,0,1024,768)
    vm.start_at_script(10).unwrap();
    let mut found_three_chara = false;
    for _ in 0..80 {
        match vm.step_until_yield().unwrap() {
            VmYield::WaitClick => {
                if let (Some(s0), Some(s1), Some(s2)) = (
                    &vm.stage.chara_slots[0],
                    &vm.stage.chara_slots[1],
                    &vm.stage.chara_slots[2],
                ) {
                    assert_eq!(s0.normalized_rect(), (0, 0, 720, 768, 304, 0), "槽位0(左)几何应为 dst=(0,0,720,768) src=(304,0)");
                    assert_eq!(s1.normalized_rect(), (304, 0, 720, 768, 0, 0), "槽位1(右)几何应为 dst=(304,0,720,768) src=(0,0)");
                    assert_eq!(s2.normalized_rect(), (0, 0, 1024, 768, 0, 0), "槽位2(中)几何应为 dst=(0,0,1024,768) src=(0,0)");
                    found_three_chara = true;
                    break;
                }
            }
            VmYield::WaitTimer(_) => {}
            _ => break,
        }
    }
    assert!(found_three_chara, "scrp0010 应出现三人同屏站位");

    // 校验旧存档缺失几何字段时的 serde default 与 normalized_rect 回退
    let legacy_json = r#"{"chara_id":66,"mask_id":0,"visible":true}"#;
    let legacy_slot: odn_core::CharaSlotState = serde_json::from_str(legacy_json).unwrap();
    assert_eq!(legacy_slot.normalized_rect(), (0, 0, 1024, 768, 0, 0));
    assert!(mem_ended, "第一幕回想应正常抵达 CP_End");

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

/// 审计第 2 轮专项单测：覆盖 P0-2 / P0-4 / P0-6 / P0-8 / P1-5 / P1-6 / madvise(12)。
#[test]
fn verify_audit_round2_p0_p1_and_madvise() {
    let Some(vfs) = require_raw_game() else { return };
    let decoder = TextDecoder::from_vfs(&vfs).unwrap();
    let (scripts, _) = load_and_audit_all_scripts(&vfs, &decoder).unwrap();
    let catalog = StaticCatalog::extract(&vfs, &decoder, &scripts).unwrap();

    // 1. Batch 4 前置 #1 (madvise) & P0-2 (大小写无关根目录探测)
    assert_eq!(vfs.advise_dontneed(), 12, "应覆盖全部 12 个 Mmap (6 主包 + 6 语音包)");
    assert!(GameVfs::probe_game_root(&raw_game_dir()).is_some());
    assert!(GameVfs::probe_game_root(raw_game_dir().parent().unwrap()).is_some());

    // 2. P0-6 & P0-8: 首次 Rollback 立即退回上一句 + Backlog 同步截断 + current_msg_was_read 精准判定
    let mut vm = OdnVm::new(scripts.clone(), GlobalProgress::default());
    vm.start_at_script(10).unwrap();
    let mut click_msgs: Vec<(usize, String, usize)> = Vec::new();
    while click_msgs.len() < 4 {
        match vm.step_until_yield().unwrap() {
            VmYield::WaitClick => {
                assert!(
                    !vm.stage.current_msg_was_read,
                    "全新进度首读第 {} 句时 current_msg_was_read 应为 false",
                    click_msgs.len()
                );
                click_msgs.push((
                    vm.current_pc(),
                    vm.stage.message_text.clone(),
                    vm.backlog.len(),
                ));
            }
            VmYield::WaitTimer(_) => {}
            other => panic!("scrp0010 预期外让出: {:?}", other),
        }
    }
    assert_eq!(vm.rollback.len(), 3, "4 句对白应压入 3 个前驱快照");
    // 首次 Rollback 必须立刻退回第 3 句（click_msgs[2]），绝不原地不动
    assert!(vm.rollback_step(), "首次回滚应成功");
    assert_eq!(vm.current_pc(), click_msgs[2].0, "首次回滚应立刻退回上一句 PC");
    assert_eq!(vm.stage.message_text, click_msgs[2].1, "首次回滚应立刻恢复上一句文案");
    assert_eq!(vm.backlog.len(), click_msgs[2].2, "首次回滚应同步截断尾部 1 条 Backlog");
    // 再次推进应走回第 4 句，且此时已读标记为 true、Backlog 长度零重复
    loop {
        match vm.step_until_yield().unwrap() {
            VmYield::WaitClick => break,
            VmYield::WaitTimer(_) => {}
            other => panic!("重推第 4 句异常: {:?}", other),
        }
    }
    assert_eq!(vm.stage.message_text, click_msgs[3].1);
    assert_eq!(vm.backlog.len(), click_msgs[3].2, "回滚后重新推进不得重复写入 Backlog");
    assert!(
        vm.stage.current_msg_was_read,
        "回滚后重进已读过的第 4 句时 current_msg_was_read 应为 true"
    );
    // 再推进一句全新第 5 句，current_msg_was_read 必须翻回 false
    loop {
        match vm.step_until_yield().unwrap() {
            VmYield::WaitClick => break,
            VmYield::WaitTimer(_) => {}
            other => panic!("推进第 5 句异常: {:?}", other),
        }
    }
    assert!(
        !vm.stage.current_msg_was_read,
        "进入全新未读第 5 句时 current_msg_was_read 必须为 false（供 skip_unread=false 停快进）"
    );

    // 3. P0-4: 实盘验证 FadeOUT(bg#9 白) 后接 SetWait 不覆写 screen_effect，以及 Shake 后 ChangeBackGround 清震屏
    let mut saw_white_or_red_fade = false;
    let mut saw_shake_cleared_by_bg = false;
    for &sid in &[10u32, 11, 12, 13, 14, 15, 20, 24] {
        vm.start_at_script(sid).unwrap();
        let mut prev_was_shake = false;
        for _ in 0..400 {
            let y = vm.step_until_yield().unwrap();
            match &vm.stage.screen_effect {
                odn_core::ScreenEffect::FadeOut { bg_id, .. } if *bg_id == 9 || *bg_id == 10 => {
                    assert_eq!(vm.stage.fade_bg_id, Some(*bg_id));
                    saw_white_or_red_fade = true;
                }
                odn_core::ScreenEffect::Shake { .. } => {
                    prev_was_shake = true;
                }
                odn_core::ScreenEffect::None if prev_was_shake => {
                    saw_shake_cleared_by_bg = true;
                    prev_was_shake = false;
                }
                _ => {
                    prev_was_shake = false;
                }
            }
            if matches!(y, VmYield::WaitTimer(_)) {
                assert!(
                    !matches!(vm.stage.screen_effect, odn_core::ScreenEffect::Wait { .. }),
                    "SetWait 不得覆写 screen_effect"
                );
            }
            match y {
                VmYield::WaitChoice(_) => vm.choose(0).unwrap(),
                VmYield::ScriptEnded | VmYield::EndingReached { .. } => break,
                _ => {}
            }
        }
    }
    assert!(saw_white_or_red_fade, "应覆盖实盘白/红 FadeOUT 保留 fade_bg_id");
    assert!(saw_shake_cleared_by_bg, "应覆盖实盘 Shake 后 ChangeBackGround 清除震屏");

    // 4. P0-6 & P1-5: 第 27 格 3 合 1 选项态存档读档不逃逸主线，切子分支清旧立绘与特效
    vm.global.options.unlock_all_preview = true;
    let mem27 = &catalog.memories[26];
    vm.start_memory(mem27).unwrap();
    let mut reached_mem27_choice = false;
    for _ in 0..2000 {
        match vm.step_until_yield().unwrap() {
            VmYield::WaitChoice(ch) => {
                assert_eq!(ch.options.len(), 2);
                reached_mem27_choice = true;
                break;
            }
            VmYield::WaitClick | VmYield::WaitTimer(_) => {}
            other => panic!("第 27 格未到达 3 合 1 选项: {:?}", other),
        }
    }
    assert!(reached_mem27_choice);
    // 在 3 合 1 选项态模拟存读档往返（验证 memory_pending_choice_branches 完整保留）
    let saved_mem27 = vm.to_save_slot("test_mem27");
    vm.load_save_slot(&saved_mem27).unwrap();
    // 选第 0 项应安全切入 scrp0052 子分支并清空残留立绘，绝不逃逸进主线 scrp0051
    vm.choose(0).unwrap();
    assert_eq!(vm.current_script_id(), 52, "3 合 1 读档后选择第 0 项必须进入 scrp0052 子分支");
    assert!(
        vm.stage.chara_slots.iter().all(|s| s.is_none()),
        "切入回想子分支时必须清除主段残留立绘"
    );
    assert_eq!(vm.stage.screen_effect, odn_core::ScreenEffect::None);
    vm.global.options.unlock_all_preview = false;

    // 5. P1-6: Chart 中后期章节静态推导路线计数器（零硬编码）
    for &late_sid in &[38u32, 40, 43, 47, 50] {
        let ch = catalog
            .story_chapters
            .iter()
            .find(|c| c.script_id == late_sid)
            .unwrap_or_else(|| panic!("应存在主线章节 scrp{:04}", late_sid));
        assert!(
            !ch.inferred_counters.is_empty(),
            "中后期章节 scrp{:04} 应静态推导出前置路线计数器",
            late_sid
        );
        vm.start_at_script_with_counters(late_sid, &ch.inferred_counters)
            .unwrap();
        assert!(!vm.counters.is_empty());
    }
}

/// 全量图像多线程并行解码验真（289 背景 + 176 立绘 + 35 UI + 52 名框 = 552 张）。
///
/// 遵循多线程并行规范（`std::thread::scope` 动态按 CPU 核数分片），标 `#[ignore]` 供重度扫雷调用。
#[test]
#[ignore]
fn verify_all_552_images_parallel() {
    let Some(vfs) = require_raw_game() else { return };
    let started = Instant::now();

    let mut tasks: Vec<(ImagePackKind, usize)> = Vec::with_capacity(552);
    for i in 0..vfs.bg_pack.len() {
        tasks.push((ImagePackKind::Background, i));
    }
    for i in 0..vfs.chara_pack.len() {
        tasks.push((ImagePackKind::Character, i));
    }
    for i in 0..vfs.ui_pack.len() {
        tasks.push((ImagePackKind::SystemUi, i));
    }
    for i in 0..vfs.name_pack.len() {
        tasks.push((ImagePackKind::NameWindow, i));
    }
    assert_eq!(tasks.len(), 552, "总图像数应为 289+176+35+52 = 552");

    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    let chunk_size = (tasks.len() + threads - 1) / threads;
    let decoded_ok = AtomicUsize::new(0);
    let total_rgba_bytes = AtomicUsize::new(0);

    std::thread::scope(|s| {
        for chunk in tasks.chunks(chunk_size) {
            let vfs_ref = &vfs;
            let ok_ref = &decoded_ok;
            let bytes_ref = &total_rgba_bytes;
            s.spawn(move || {
                for &(kind, idx) in chunk {
                    let img = decode_image_uncached(vfs_ref, kind, idx)
                        .unwrap_or_else(|e| panic!("解码 {:?}:#{} 失败: {}", kind, idx, e));
                    match kind {
                        ImagePackKind::Background | ImagePackKind::Character => {
                            assert_eq!((img.width, img.height), (STAGE_WIDTH, STAGE_HEIGHT));
                        }
                        ImagePackKind::SystemUi => {
                            let valid_dim = (img.width, img.height) == (STAGE_WIDTH, STAGE_HEIGHT)
                                || (img.width, img.height) == (256, 256);
                            assert!(valid_dim, "data07:#{} 尺寸异常: {}x{}", idx, img.width, img.height);
                        }
                        ImagePackKind::NameWindow => {
                            assert_eq!(
                                (img.width, img.height),
                                (NAME_WINDOW_WIDTH, NAME_WINDOW_HEIGHT)
                            );
                        }
                    }
                    assert_eq!(img.rgba.len(), (img.width as usize) * (img.height as usize) * 4);
                    ok_ref.fetch_add(1, Ordering::Relaxed);
                    bytes_ref.fetch_add(img.rgba.len(), Ordering::Relaxed);
                }
            });
        }
    });

    let elapsed = started.elapsed();
    let count = decoded_ok.load(Ordering::Relaxed);
    let mb = total_rgba_bytes.load(Ordering::Relaxed) as f64 / (1024.0 * 1024.0);
    assert_eq!(count, 552);
    eprintln!(
        "[全量图像多线程并行验真通过] {}/552 张全部解码成功，累计 {:.1} MiB RGBA8，{} 线程耗时 {:.2}s",
        count,
        mb,
        threads,
        elapsed.as_secs_f64()
    );
}
