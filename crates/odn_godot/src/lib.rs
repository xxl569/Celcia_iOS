//! `odn_godot` — 《圣骑士塞尔西娅 ～恶毒的公主～》（VALKYRIA ODN）Godot 4.3 GDExtension 桥接层。
//!
//! 严格遵守架构红线：
//! - 同时输出 `cdylib`（Windows PC `.dll`）与 `staticlib`（iOS arm64 `.a`）
//! - 单向数据流（No Double State）：Rust `odn_core` 为唯一真相源，Godot 表现层仅按 Dirty Flags 增量消费
//! - 所有 `#[func]` 强制包裹 `std::panic::catch_unwind`，杜绝跨 FFI 崩溃
//! - 内存硬线：图像 LRU `<= 48 MiB`（`on_memory_warning` 压降至 `<= 16 MiB`），SE 缓存 `<= 16 MiB`，Voice 零缓存播完即释

#![allow(clippy::result_large_err)]

use std::collections::HashMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use godot::prelude::*;
use odn_core::{
    decode_image_uncached, load_and_audit_all_scripts, read_bgcv_ogg, read_bgm_ogg,
    read_voice_ogg, DirtyFlags, GameOptions, GameVfs, ImageCache, ImagePackKind, JsonSaveStore,
    NamePlateStyle, OdnVm, OriginalFlagData, RgbaImage, ScreenEffect, SeAudioCache, StaticCatalog,
    TextDecoder, VmYield, IMAGE_LRU_MAX_BYTES, NAME_WINDOW_HEIGHT, NAME_WINDOW_WIDTH,
    SE_LRU_MAX_BYTES, STAGE_HEIGHT, STAGE_WIDTH,
};

struct OdnGdExtension;

#[gdextension]
unsafe impl ExtensionLibrary for OdnGdExtension {}

struct RuntimeSession {
    vfs: GameVfs,
    decoder: TextDecoder,
    catalog: StaticCatalog,
    save_store: JsonSaveStore,
    vm: OdnVm,
    image_cache: ImageCache,
    se_cache: SeAudioCache,
    last_yield: Option<VmYield>,
    /// 进入回想模式前暂存的主线书签（播完回想无缝恢复，绝不污染主线进度）。
    memory_return_bookmark: Option<odn_core::SaveSlotData>,
    /// 缓存 `FadeOUT(bg_id)` 对应的纯色遮罩采样（从外置 `data00.odn` 实时采样，零硬编码）。
    fade_color_cache: HashMap<u32, Color>,
}

impl RuntimeSession {
    fn open(asset_dir: PathBuf, save_dir: PathBuf) -> Result<Self, String> {
        let vfs = GameVfs::open(&asset_dir).map_err(|e| e.to_string())?;
        let decoder = TextDecoder::from_vfs(&vfs).map_err(|e| e.to_string())?;
        let (scripts, _audit) =
            load_and_audit_all_scripts(&vfs, &decoder).map_err(|e| e.to_string())?;
        let catalog =
            StaticCatalog::extract(&vfs, &decoder, &scripts).map_err(|e| e.to_string())?;
        let save_store = JsonSaveStore::new(&save_dir).map_err(|e| e.to_string())?;
        let mut global = save_store.load_global().map_err(|e| e.to_string())?;

        // 兼容只读加载原版 Flag.odn（优先 game/data/Flag.odn，其次 ../存档/data/Flag.odn）
        if let Ok(Some(orig_flag)) = OriginalFlagData::load_optional_from_vfs(&vfs) {
            global.import_original_flag_readonly(&orig_flag);
        }

        let vm = OdnVm::new(scripts, global);
        Ok(Self {
            vfs,
            decoder,
            catalog,
            save_store,
            vm,
            image_cache: ImageCache::new(IMAGE_LRU_MAX_BYTES),
            se_cache: SeAudioCache::new(SE_LRU_MAX_BYTES),
            last_yield: None,
            memory_return_bookmark: None,
            fade_color_cache: HashMap::new(),
        })
    }

    /// 采样外置 `data00.odn` 指定遮罩图的中心像素颜色（如 `bg#8` 黑、`bg#9` 白、`bg#10` 红），不占用主图像 LRU。
    fn resolve_fade_color(&mut self, bg_id: u32) -> Color {
        if let Some(&col) = self.fade_color_cache.get(&bg_id) {
            return col;
        }
        let sampled = match decode_image_uncached(&self.vfs, ImagePackKind::Background, bg_id as usize) {
            Ok(img) if img.width > 0 && img.height > 0 => {
                let cx = (img.width / 2) as usize;
                let cy = (img.height / 2) as usize;
                let off = (cy * (img.width as usize) + cx) * 4;
                if off + 3 < img.rgba.len() {
                    Color::from_rgba8(img.rgba[off], img.rgba[off + 1], img.rgba[off + 2], 255)
                } else {
                    Color::from_rgba8(0, 0, 0, 255)
                }
            }
            _ => Color::from_rgba8(0, 0, 0, 255),
        };
        self.fade_color_cache.insert(bg_id, sampled);
        sampled
    }
}

/// 暴露给 Godot 4.3 的核心引擎桥接节点（单一权威状态源）。
#[derive(GodotClass)]
#[class(base = Node)]
pub struct OdnEngine {
    base: Base<Node>,
    session: Option<RuntimeSession>,
    last_error: String,
}

#[godot_api]
impl INode for OdnEngine {
    fn init(base: Base<Node>) -> Self {
        Self {
            base,
            session: None,
            last_error: String::new(),
        }
    }
}

impl OdnEngine {
    /// 统一 `catch_unwind` FFI 防火墙：任何内部 panic 均被拦截记录并返回安全兜底值。
    fn guarded<T, F>(&mut self, fallback: T, f: F) -> T
    where
        F: FnOnce(&mut Self) -> T,
    {
        match catch_unwind(AssertUnwindSafe(|| f(self))) {
            Ok(v) => v,
            Err(payload) => {
                let msg = if let Some(s) = payload.downcast_ref::<&str>() {
                    (*s).to_string()
                } else if let Some(s) = payload.downcast_ref::<String>() {
                    s.clone()
                } else {
                    "未知 Rust panic".to_string()
                };
                self.last_error = format!("FFI panic 已拦截: {}", msg);
                godot_error!("[odn_godot] {}", self.last_error);
                fallback
            }
        }
    }

    fn set_err(&mut self, msg: impl Into<String>) {
        self.last_error = msg.into();
    }
}

fn now_timestamp_string() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("{}", secs)
}

fn image_to_dict(img: &RgbaImage) -> Dictionary {
    let mut d = Dictionary::new();
    d.set("width", img.width as i32);
    d.set("height", img.height as i32);
    d.set("rgba", PackedByteArray::from(img.rgba.as_slice()));
    d
}

fn yield_to_dict(y: &VmYield, dirty_flags: u32) -> Dictionary {
    let mut d = Dictionary::new();
    d.set("dirty_flags", dirty_flags as i32);
    match y {
        VmYield::WaitClick => {
            d.set("kind", "wait_click");
        }
        VmYield::WaitChoice(choice) => {
            d.set("kind", "wait_choice");
            let mut opts = PackedStringArray::new();
            for o in &choice.options {
                opts.push(o);
            }
            d.set("options", opts);
            d.set("is_timed", choice.is_timed);
            d.set("timeout_sec", choice.timeout_sec.unwrap_or(-1));
        }
        VmYield::WaitTimer(ms) => {
            d.set("kind", "wait_timer");
            d.set("wait_ms", *ms as i32);
        }
        VmYield::EndingReached { sysm_id } => {
            d.set("kind", "ending");
            d.set("sysm_id", *sysm_id as i32);
        }
        VmYield::MemoryEnded { cp_id } => {
            d.set("kind", "memory_ended");
            d.set("cp_id", *cp_id as i32);
        }
        VmYield::ScriptEnded => {
            d.set("kind", "script_ended");
        }
    }
    d
}

fn screen_effect_to_dict(eff: &ScreenEffect) -> Dictionary {
    let mut d = Dictionary::new();
    match eff {
        ScreenEffect::None => {
            d.set("kind", "none");
        }
        ScreenEffect::FadeOut { bg_id, speed } => {
            d.set("kind", "fade_out");
            d.set("bg_id", *bg_id as i32);
            d.set("speed", *speed);
        }
        ScreenEffect::FadeIn { speed } => {
            d.set("kind", "fade_in");
            d.set("speed", *speed);
        }
        ScreenEffect::PatternTransition {
            pattern_id,
            speed,
            mode,
        } => {
            d.set("kind", "pattern");
            d.set("pattern_id", *pattern_id as i32);
            d.set("speed", *speed);
            d.set("mode", *mode);
        }
        ScreenEffect::Shake {
            kind,
            intensity,
            duration_ms,
        } => {
            d.set("kind", "shake");
            d.set("shake_kind", *kind);
            d.set("intensity", *intensity);
            d.set("duration_ms", *duration_ms as i32);
        }
        ScreenEffect::Wait { ms } => {
            d.set("kind", "wait");
            d.set("ms", *ms as i32);
        }
    }
    d
}

fn options_to_dict(opts: &GameOptions) -> Dictionary {
    let mut d = Dictionary::new();
    d.set("master_volume", opts.master_volume);
    d.set("bgm_volume", opts.bgm_volume);
    d.set("bgm_muted", opts.bgm_muted);
    d.set("se_volume", opts.se_volume);
    d.set("se_muted", opts.se_muted);
    d.set("voice_volume", opts.voice_volume);
    d.set("voice_muted", opts.voice_muted);
    d.set("bgse_volume", opts.bgse_volume);
    d.set("bgse_muted", opts.bgse_muted);
    d.set("bgcv_volume", opts.bgcv_volume);
    d.set("bgcv_muted", opts.bgcv_muted);
    d.set("text_speed", opts.text_speed as i32);
    d.set("auto_wait_ms", opts.auto_wait_ms as i32);
    d.set("skip_unread", opts.skip_unread);
    d.set(
        "window_color",
        Color::from_rgba8(
            opts.window_color_rgba[0],
            opts.window_color_rgba[1],
            opts.window_color_rgba[2],
            opts.window_color_rgba[3],
        ),
    );
    d.set(
        "name_plate_style",
        match opts.name_plate_style {
            NamePlateStyle::OriginalSprite => 0i32,
            NamePlateStyle::HdChineseLabel => 1i32,
        },
    );
    d.set("unlock_all_preview", opts.unlock_all_preview);
    d
}

fn apply_options_dict(opts: &mut GameOptions, dict: &Dictionary) {
    if let Some(v) = dict.get("master_volume") {
        if let Ok(f) = v.try_to::<f32>() {
            opts.master_volume = f.clamp(0.0, 1.0);
        }
    }
    if let Some(v) = dict.get("bgm_volume") {
        if let Ok(f) = v.try_to::<f32>() {
            opts.bgm_volume = f.clamp(0.0, 1.0);
        }
    }
    if let Some(v) = dict.get("bgm_muted") {
        if let Ok(b) = v.try_to::<bool>() {
            opts.bgm_muted = b;
        }
    }
    if let Some(v) = dict.get("se_volume") {
        if let Ok(f) = v.try_to::<f32>() {
            opts.se_volume = f.clamp(0.0, 1.0);
        }
    }
    if let Some(v) = dict.get("se_muted") {
        if let Ok(b) = v.try_to::<bool>() {
            opts.se_muted = b;
        }
    }
    if let Some(v) = dict.get("voice_volume") {
        if let Ok(f) = v.try_to::<f32>() {
            opts.voice_volume = f.clamp(0.0, 1.0);
        }
    }
    if let Some(v) = dict.get("voice_muted") {
        if let Ok(b) = v.try_to::<bool>() {
            opts.voice_muted = b;
        }
    }
    if let Some(v) = dict.get("bgse_volume") {
        if let Ok(f) = v.try_to::<f32>() {
            opts.bgse_volume = f.clamp(0.0, 1.0);
        }
    }
    if let Some(v) = dict.get("bgse_muted") {
        if let Ok(b) = v.try_to::<bool>() {
            opts.bgse_muted = b;
        }
    }
    if let Some(v) = dict.get("bgcv_volume") {
        if let Ok(f) = v.try_to::<f32>() {
            opts.bgcv_volume = f.clamp(0.0, 1.0);
        }
    }
    if let Some(v) = dict.get("bgcv_muted") {
        if let Ok(b) = v.try_to::<bool>() {
            opts.bgcv_muted = b;
        }
    }
    if let Some(v) = dict.get("text_speed") {
        if let Ok(n) = v.try_to::<i32>() {
            opts.text_speed = n.clamp(0, 100) as u8;
        }
    }
    if let Some(v) = dict.get("auto_wait_ms") {
        if let Ok(n) = v.try_to::<i32>() {
            opts.auto_wait_ms = n.clamp(200, 10000) as u32;
        }
    }
    if let Some(v) = dict.get("skip_unread") {
        if let Ok(b) = v.try_to::<bool>() {
            opts.skip_unread = b;
        }
    }
    if let Some(v) = dict.get("window_color") {
        if let Ok(col) = v.try_to::<Color>() {
            opts.window_color_rgba = [
                (col.r.clamp(0.0, 1.0) * 255.0).round() as u8,
                (col.g.clamp(0.0, 1.0) * 255.0).round() as u8,
                (col.b.clamp(0.0, 1.0) * 255.0).round() as u8,
                (col.a.clamp(0.0, 1.0) * 255.0).round() as u8,
            ];
        }
    }
    if let Some(v) = dict.get("name_plate_style") {
        if let Ok(n) = v.try_to::<i32>() {
            opts.name_plate_style = if n == 1 {
                NamePlateStyle::HdChineseLabel
            } else {
                NamePlateStyle::OriginalSprite
            };
        }
    }
    if let Some(v) = dict.get("unlock_all_preview") {
        if let Ok(b) = v.try_to::<bool>() {
            opts.unlock_all_preview = b;
        }
    }
}

#[godot_api]
impl OdnEngine {
    /// P0-2: 大小写无关探测目录是否包含 `data00.odn`（或 `game/data00.odn`），适配 iOS APFS。
    #[func]
    fn dir_contains_odn_ci(&mut self, dir_path: GString) -> bool {
        self.guarded(false, |_this| {
            let s = dir_path.to_string();
            if s.is_empty() {
                return false;
            }
            GameVfs::probe_game_root(Path::new(&s)).is_some()
        })
    }

    /// 挂载只读游戏资产目录与独立 JSON 存档目录。
    #[func]
    fn mount_game(&mut self, asset_dir: GString, save_dir: GString) -> bool {
        self.guarded(false, |this| {
            this.last_error.clear();
            let asset_path = PathBuf::from(asset_dir.to_string());
            let save_path = PathBuf::from(save_dir.to_string());
            match RuntimeSession::open(asset_path, save_path) {
                Ok(sess) => {
                    this.session = Some(sess);
                    true
                }
                Err(err) => {
                    this.set_err(err);
                    this.session = None;
                    false
                }
            }
        })
    }

    /// 显式卸载会话并释放全部内存缓存（确保退出时零残留）。
    #[func]
    fn unmount_game(&mut self) {
        self.guarded((), |this| {
            this.session = None;
            this.last_error.clear();
        });
    }

    /// 是否已挂载资产目录。
    #[func]
    fn is_mounted(&mut self) -> bool {
        self.guarded(false, |this| this.session.is_some())
    }

    /// 获取最近一次错误信息。
    #[func]
    fn get_last_error(&mut self) -> GString {
        self.guarded(GString::new(), |this| GString::from(this.last_error.as_str()))
    }

    /// 获取 `uif_config.json` 中的汉化游戏窗口标题。
    #[func]
    fn get_window_title(&mut self) -> GString {
        self.guarded(GString::new(), |this| {
            this.session
                .as_ref()
                .and_then(|s| s.decoder.window_title())
                .map(GString::from)
                .unwrap_or_else(|| GString::from("圣骑士塞尔西娅 ～恶毒的公主～"))
        })
    }

    /// 当前是否处于回想播放模式。
    #[func]
    fn is_memory_mode(&mut self) -> bool {
        self.guarded(false, |this| {
            this.session
                .as_ref()
                .is_some_and(|s| s.vm.memory_mode_cp.is_some())
        })
    }

    /// 响应系统挂起或低内存警告：归还 12 个 mmap 只读物理页（Unix/iOS），清空 SE 缓冲并压降图像 LRU 至 `<= 16 MiB`。
    #[func]
    fn on_memory_warning(&mut self) -> i64 {
        self.guarded(0, |this| {
            let Some(sess) = this.session.as_mut() else {
                return 0;
            };
            let _ = sess.vfs.advise_dontneed();
            sess.se_cache.clear();
            sess.image_cache.trim_for_background() as i64
        })
    }

    /// 返回当前 Rust 侧内存与缓存统计（用于自动化压测与监控）。
    #[func]
    fn get_memory_stats(&mut self) -> Dictionary {
        self.guarded(Dictionary::new(), |this| {
            let mut d = Dictionary::new();
            if let Some(sess) = this.session.as_ref() {
                let (hits, misses, evictions) = sess.image_cache.stats();
                d.set("image_lru_bytes", sess.image_cache.current_bytes() as i64);
                d.set("image_lru_max_bytes", sess.image_cache.max_bytes() as i64);
                d.set("image_lru_count", sess.image_cache.len() as i32);
                d.set("image_lru_hits", hits as i64);
                d.set("image_lru_misses", misses as i64);
                d.set("image_lru_evictions", evictions as i64);
                d.set("se_lru_bytes", sess.se_cache.current_bytes() as i64);
                d.set("se_lru_max_bytes", SE_LRU_MAX_BYTES as i64);
                d.set("rollback_len", sess.vm.rollback.len() as i32);
                d.set(
                    "mmap_count",
                    (6 + sess.vfs.voice_packs.iter().flatten().count()) as i32,
                );
            }
            d
        })
    }

    /// 开启新游戏（从 `scrp0000` 起跑）。
    #[func]
    fn start_new_game(&mut self) -> bool {
        self.guarded(false, |this| {
            let Some(sess) = this.session.as_mut() else {
                this.set_err("尚未挂载游戏资产");
                return false;
            };
            sess.last_yield = None;
            match sess.vm.start_new_game() {
                Ok(()) => true,
                Err(e) => {
                    this.set_err(e.to_string());
                    false
                }
            }
        })
    }

    /// 从指定脚本编号直跳启动（用于 Chart 直跳或 `--script` 参数）。
    #[func]
    fn start_at_script(&mut self, script_id: i32) -> bool {
        self.guarded(false, |this| {
            let Some(sess) = this.session.as_mut() else {
                this.set_err("尚未挂载游戏资产");
                return false;
            };
            if script_id < 0 {
                this.set_err(format!("非法 script_id: {}", script_id));
                return false;
            }
            sess.last_yield = None;
            match sess.vm.start_at_script(script_id as u32) {
                Ok(()) => true,
                Err(e) => {
                    this.set_err(e.to_string());
                    false
                }
            }
        })
    }

    /// 直跳至指定脚本的第 `block_index` 个对白/交互点（用于 `--script` + `--block` 断点联调）。
    #[func]
    fn jump_to_script_block(&mut self, script_id: i32, block_index: i32) -> Dictionary {
        self.guarded(Dictionary::new(), |this| {
            let Some(sess) = this.session.as_mut() else {
                let mut d = Dictionary::new();
                d.set("kind", "error");
                d.set("error", "尚未挂载游戏资产");
                return d;
            };
            if script_id < 0 {
                let mut d = Dictionary::new();
                d.set("kind", "error");
                d.set("error", "非法 script_id");
                return d;
            }
            if let Err(e) = sess.vm.start_at_script(script_id as u32) {
                this.set_err(e.to_string());
                let mut d = Dictionary::new();
                d.set("kind", "error");
                d.set("error", e.to_string());
                return d;
            }
            let target_steps = block_index.max(0) as usize;
            let mut last = VmYield::ScriptEnded;
            for step in 0..=target_steps {
                match sess.vm.step_until_yield() {
                    Ok(y) => {
                        last = y.clone();
                        match y {
                            VmYield::WaitTimer(_) => continue,
                            VmYield::WaitChoice(_) if step < target_steps => {
                                let _ = sess.vm.choose(0);
                            }
                            VmYield::EndingReached { .. }
                            | VmYield::MemoryEnded { .. }
                            | VmYield::ScriptEnded => break,
                            _ => {}
                        }
                    }
                    Err(e) => {
                        this.set_err(e.to_string());
                        let mut d = Dictionary::new();
                        d.set("kind", "error");
                        d.set("error", e.to_string());
                        return d;
                    }
                }
            }
            sess.vm.dirty = DirtyFlags(DirtyFlags::ALL);
            sess.last_yield = Some(last.clone());
            yield_to_dict(&last, sess.vm.dirty.0)
        })
    }

    /// P1-6: Chart 流程图直跳（自动注入沿前驱图静态推导的路线计数器，防止中后期 `GetCount` 恒锁死）。
    #[func]
    fn jump_to_chart_chapter(&mut self, script_id: i32) -> Dictionary {
        self.guarded(Dictionary::new(), |this| {
            let Some(sess) = this.session.as_mut() else {
                let mut d = Dictionary::new();
                d.set("kind", "error");
                d.set("error", "尚未挂载游戏资产");
                return d;
            };
            if script_id < 0 {
                let mut d = Dictionary::new();
                d.set("kind", "error");
                d.set("error", "非法 script_id");
                return d;
            }
            let sid = script_id as u32;
            let inferred = sess
                .catalog
                .story_chapters
                .iter()
                .find(|c| c.script_id == sid)
                .map(|c| c.inferred_counters.clone())
                .unwrap_or_default();
            if let Err(e) = sess.vm.start_at_script_with_counters(sid, &inferred) {
                this.set_err(e.to_string());
                let mut d = Dictionary::new();
                d.set("kind", "error");
                d.set("error", e.to_string());
                return d;
            }
            let mut last = VmYield::ScriptEnded;
            for _ in 0..16 {
                match sess.vm.step_until_yield() {
                    Ok(y) => {
                        last = y.clone();
                        if !matches!(y, VmYield::WaitTimer(_)) {
                            break;
                        }
                    }
                    Err(e) => {
                        this.set_err(e.to_string());
                        let mut d = Dictionary::new();
                        d.set("kind", "error");
                        d.set("error", e.to_string());
                        return d;
                    }
                }
            }
            sess.vm.dirty = DirtyFlags(DirtyFlags::ALL);
            sess.last_yield = Some(last.clone());
            yield_to_dict(&last, sess.vm.dirty.0)
        })
    }

    /// 从静态目录中的第 `mem_index` 幕回想开始播放（自动暂存主线书签，播完零污染恢复）。
    #[func]
    fn start_memory_index(&mut self, mem_index: i32) -> bool {
        self.guarded(false, |this| {
            let Some(sess) = this.session.as_mut() else {
                this.set_err("尚未挂载游戏资产");
                return false;
            };
            if mem_index < 0 || (mem_index as usize) >= sess.catalog.memories.len() {
                this.set_err(format!("回想索引越界: {}", mem_index));
                return false;
            }
            if sess.vm.memory_mode_cp.is_none() {
                sess.memory_return_bookmark = Some(sess.vm.to_save_slot("memory_bookmark"));
            }
            let entry = sess.catalog.memories[mem_index as usize].clone();
            sess.last_yield = None;
            match sess.vm.start_memory(&entry) {
                Ok(()) => true,
                Err(e) => {
                    this.set_err(e.to_string());
                    false
                }
            }
        })
    }

    /// 退出回想模式并无损恢复进入前的主线进度（确保回想绝不污染主线状态）。
    #[func]
    fn exit_memory_and_restore(&mut self) -> bool {
        self.guarded(false, |this| {
            let Some(sess) = this.session.as_mut() else {
                return false;
            };
            sess.vm.clear_memory_mode();
            if let Some(bm) = sess.memory_return_bookmark.take() {
                let ok = sess.vm.load_save_slot(&bm).is_ok();
                sess.last_yield = Some(VmYield::WaitClick);
                return ok;
            }
            true
        })
    }

    /// 显式落盘全局进度 `global.json`（供退出游戏前无损保存调用）。
    #[func]
    fn flush_global_progress(&mut self) -> bool {
        self.guarded(false, |this| {
            let Some(sess) = this.session.as_ref() else {
                return false;
            };
            match sess.save_store.save_global(&sess.vm.global) {
                Ok(()) => true,
                Err(e) => {
                    this.set_err(e.to_string());
                    false
                }
            }
        })
    }

    /// 推进 VM 直至下一个交互让出点，返回让出类型与当前 Dirty Flags。
    #[func]
    fn step_until_yield(&mut self) -> Dictionary {
        self.guarded(Dictionary::new(), |this| {
            let Some(sess) = this.session.as_mut() else {
                let mut d = Dictionary::new();
                d.set("kind", "error");
                d.set("error", "尚未挂载游戏资产");
                return d;
            };
            match sess.vm.step_until_yield() {
                Ok(y) => {
                    sess.last_yield = Some(y.clone());
                    yield_to_dict(&y, sess.vm.dirty.0)
                }
                Err(e) => {
                    this.set_err(e.to_string());
                    let mut d = Dictionary::new();
                    d.set("kind", "error");
                    d.set("error", e.to_string());
                    d
                }
            }
        })
    }

    /// 提交分支选项下标（0-based）。
    #[func]
    fn submit_choice(&mut self, choice_index: i32) -> bool {
        self.guarded(false, |this| {
            let Some(sess) = this.session.as_mut() else {
                return false;
            };
            if choice_index < 0 {
                return false;
            }
            match sess.vm.choose(choice_index as usize) {
                Ok(()) => {
                    sess.last_yield = None;
                    true
                }
                Err(e) => {
                    this.set_err(e.to_string());
                    false
                }
            }
        })
    }

    /// 回滚一步（恢复上一步对白/选择快照并置 `DirtyFlags::ALL`）。
    #[func]
    fn rollback_step(&mut self) -> bool {
        self.guarded(false, |this| {
            let Some(sess) = this.session.as_mut() else {
                return false;
            };
            let ok = sess.vm.rollback_step();
            if ok {
                sess.last_yield = if let Some(ch) = sess.vm.stage.pending_choice.clone() {
                    Some(VmYield::WaitChoice(ch))
                } else {
                    Some(VmYield::WaitClick)
                };
            }
            ok
        })
    }

    /// 当前可用 Rollback 步数。
    #[func]
    fn get_rollback_count(&mut self) -> i32 {
        self.guarded(0, |this| {
            this.session
                .as_ref()
                .map(|s| s.vm.rollback.len() as i32)
                .unwrap_or(0)
        })
    }

    /// 读取并清零当前 Dirty Flags。
    #[func]
    fn take_dirty_flags(&mut self) -> i32 {
        self.guarded(0, |this| {
            this.session
                .as_mut()
                .map(|s| s.vm.dirty.take() as i32)
                .unwrap_or(0)
        })
    }

    /// 只读查看当前 Dirty Flags。
    #[func]
    fn peek_dirty_flags(&mut self) -> i32 {
        self.guarded(0, |this| {
            this.session
                .as_ref()
                .map(|s| s.vm.dirty.0 as i32)
                .unwrap_or(0)
        })
    }

    /// 获取当前舞台权威状态字典。
    #[func]
    fn get_stage_state(&mut self) -> Dictionary {
        self.guarded(Dictionary::new(), |this| {
            let mut d = Dictionary::new();
            let Some(sess) = this.session.as_mut() else {
                return d;
            };
            let fade_bg_id_opt = sess.vm.stage.fade_bg_id;
            let fade_col = match fade_bg_id_opt {
                Some(bid) => sess.resolve_fade_color(bid),
                None => Color::from_rgba8(0, 0, 0, 255),
            };
            let st = &sess.vm.stage;
            d.set("script_id", sess.vm.current_script_id() as i32);
            d.set("pc", sess.vm.current_pc() as i32);
            d.set("chapter_title", st.chapter_title.as_str());
            d.set("bg_id", st.bg_id.map(|v| v as i32).unwrap_or(-1));
            d.set("faded_out", st.faded_out);
            d.set("fade_bg_id", fade_bg_id_opt.map(|v| v as i32).unwrap_or(-1));
            d.set("fade_color", fade_col);
            d.set("current_msg_was_read", st.current_msg_was_read);
            d.set("name_id", st.name_id.map(|v| v as i32).unwrap_or(0));
            d.set("speaker_name", st.speaker_name.as_str());
            d.set("message_text", st.message_text.as_str());
            d.set(
                "message_color",
                Color::from_rgba8(
                    st.message_color[0],
                    st.message_color[1],
                    st.message_color[2],
                    255,
                ),
            );
            d.set("window_visible", st.window_visible);
            d.set("bgm_id", st.bgm_id.map(|v| v as i32).unwrap_or(-1));
            d.set("is_memory_mode", sess.vm.memory_mode_cp.is_some());
            d.set("screen_effect", screen_effect_to_dict(&st.screen_effect));

            // 3 个固定立绘槽位（透传规范化后的 dst_x, dst_y, width, height, src_x, src_y）
            let mut slots = Array::<Variant>::new();
            for slot_opt in &st.chara_slots {
                if let Some(ch) = slot_opt {
                    let (dst_x, dst_y, width, height, src_x, src_y) = ch.normalized_rect();
                    let mut sd = Dictionary::new();
                    sd.set("chara_id", ch.chara_id as i32);
                    sd.set("dst_x", dst_x);
                    sd.set("dst_y", dst_y);
                    sd.set("width", width);
                    sd.set("height", height);
                    sd.set("src_x", src_x);
                    sd.set("src_y", src_y);
                    sd.set("visible", ch.visible);
                    slots.push(&sd.to_variant());
                } else {
                    slots.push(&Variant::nil());
                }
            }
            d.set("chara_slots", slots);

            // 活跃 BGSE（映射为具体 se_id 数组）
            let mut active_bgse = PackedInt32Array::new();
            for slot in &st.active_bgse_slots {
                if let Some(&se_id) = st.loaded_bgse.get(slot) {
                    active_bgse.push(se_id as i32);
                }
            }
            d.set("active_bgse_ids", active_bgse);

            // 活跃 BGCV（映射为 {pack_path, voice_id} 数组）
            let mut active_bgcv = Array::<Dictionary>::new();
            for slot in &st.active_bgcv_slots {
                if let Some((pack, vid)) = st.loaded_bgcv.get(slot) {
                    let mut cvd = Dictionary::new();
                    cvd.set("pack_path", pack.as_str());
                    cvd.set("voice_id", *vid as i32);
                    active_bgcv.push(&cvd);
                }
            }
            d.set("active_bgcv", active_bgcv);

            // 待选分支
            if let Some(choice) = &st.pending_choice {
                let mut opts = PackedStringArray::new();
                for o in &choice.options {
                    opts.push(o);
                }
                d.set("choice_options", opts);
            } else {
                d.set("choice_options", PackedStringArray::new());
            }

            d
        })
    }

    /// 消费并返回本帧一次性 SE 与 Voice 触发请求。
    #[func]
    fn take_one_shot_audio(&mut self) -> Dictionary {
        self.guarded(Dictionary::new(), |this| {
            let mut d = Dictionary::new();
            d.set("se_id", -1i32);
            d.set("voice_bank", -1i32);
            d.set("voice_id", -1i32);
            if let Some(sess) = this.session.as_mut() {
                let (se, voice) = sess.vm.stage.take_one_shot_audio();
                if let Some(s) = se {
                    d.set("se_id", s as i32);
                }
                if let Some((bank, vid)) = voice {
                    d.set("voice_bank", bank as i32);
                    d.set("voice_id", vid as i32);
                }
            }
            d
        })
    }

    /// 获取最近 `limit` 条对白履历。
    #[func]
    fn get_backlog(&mut self, limit: i32) -> Array<Dictionary> {
        self.guarded(Array::new(), |this| {
            let mut arr = Array::new();
            let Some(sess) = this.session.as_ref() else {
                return arr;
            };
            let max_n = if limit <= 0 {
                sess.vm.backlog.len()
            } else {
                (limit as usize).min(sess.vm.backlog.len())
            };
            let start = sess.vm.backlog.len().saturating_sub(max_n);
            for ent in sess.vm.backlog.iter().skip(start) {
                let mut d = Dictionary::new();
                d.set("script_id", ent.script_id as i32);
                d.set("pc", ent.pc as i32);
                d.set("name_id", ent.name_id.map(|v| v as i32).unwrap_or(0));
                d.set("speaker_name", ent.speaker_name.as_str());
                d.set("text", ent.text.as_str());
                if let Some((b, vid)) = ent.voice {
                    d.set("voice_bank", b as i32);
                    d.set("voice_id", vid as i32);
                } else {
                    d.set("voice_bank", -1i32);
                    d.set("voice_id", -1i32);
                }
                arr.push(&d);
            }
            arr
        })
    }

    /// 同步解码指定封包图像并走 `<= 48 MiB` LRU 缓存。
    /// `kind`: `0=Background(data00)`, `1=Character(data01)`, `2=SystemUi(data07)`, `3=NameWindow(data08)`。
    #[func]
    fn decode_image_rgba(&mut self, kind: i32, index: i32) -> Dictionary {
        self.guarded(Dictionary::new(), |this| {
            let Some(sess) = this.session.as_mut() else {
                return Dictionary::new();
            };
            let pack_kind = match kind {
                0 => ImagePackKind::Background,
                1 => ImagePackKind::Character,
                2 => ImagePackKind::SystemUi,
                3 => ImagePackKind::NameWindow,
                _ => return Dictionary::new(),
            };
            if index < 0 {
                return Dictionary::new();
            }
            match sess
                .image_cache
                .get_or_decode(&sess.vfs, pack_kind, index as usize)
            {
                Ok(img) => image_to_dict(img),
                Err(_) => {
                    // 调试脚本偶现超界背景号（如 310），安全回退为纯黑/全透明占位，绝不抛错崩溃
                    let fallback = match pack_kind {
                        ImagePackKind::NameWindow => {
                            RgbaImage::solid(NAME_WINDOW_WIDTH, NAME_WINDOW_HEIGHT, 0, 0, 0, 0)
                        }
                        ImagePackKind::Character => {
                            RgbaImage::solid(STAGE_WIDTH, STAGE_HEIGHT, 0, 0, 0, 0)
                        }
                        _ => RgbaImage::solid(STAGE_WIDTH, STAGE_HEIGHT, 0, 0, 0, 255),
                    };
                    image_to_dict(&fallback)
                }
            }
        })
    }

    /// 解码并缩放 Gallery / 存档封面缩略图（硬限 `<= 320×240`，不占主图像 LRU）。
    #[func]
    fn decode_thumbnail_rgba(&mut self, bg_id: i32, max_w: i32, max_h: i32) -> Dictionary {
        self.guarded(Dictionary::new(), |this| {
            let Some(sess) = this.session.as_ref() else {
                return Dictionary::new();
            };
            if bg_id < 0 {
                return Dictionary::new();
            }
            let w = (max_w.clamp(32, 320)) as u32;
            let h = (max_h.clamp(24, 240)) as u32;
            match decode_image_uncached(&sess.vfs, ImagePackKind::Background, bg_id as usize) {
                Ok(img) => {
                    let thumb = img.resize_nearest(w, h);
                    image_to_dict(&thumb)
                }
                Err(_) => image_to_dict(&RgbaImage::solid(w, h, 16, 16, 24, 255)),
            }
        })
    }

    /// 按需单格切片解码背景图（整页底图仅在裁剪期临时解码，校验 Top-Down 边界，裁完即弃禁入 LRU）。
    #[func]
    fn decode_cropped_bg_rgba(
        &mut self,
        bg_id: i32,
        crop_x: i32,
        crop_y: i32,
        crop_w: i32,
        crop_h: i32,
    ) -> Dictionary {
        self.guarded(Dictionary::new(), |this| {
            let Some(sess) = this.session.as_ref() else {
                return Dictionary::new();
            };
            if bg_id < 0 || crop_x < 0 || crop_y < 0 || crop_w <= 0 || crop_h <= 0 {
                return Dictionary::new();
            }
            let w = (crop_w as u32).min(320);
            let h = (crop_h as u32).min(240);
            match decode_image_uncached(&sess.vfs, ImagePackKind::Background, bg_id as usize) {
                Ok(sheet) => match sheet.crop_rect(crop_x as u32, crop_y as u32, w, h) {
                    Ok(tile) => image_to_dict(&tile),
                    Err(e) => {
                        this.set_err(e.to_string());
                        image_to_dict(&RgbaImage::solid(w, h, 18, 22, 36, 255))
                    }
                },
                Err(e) => {
                    this.set_err(e.to_string());
                    image_to_dict(&RgbaImage::solid(w, h, 18, 22, 36, 255))
                }
            }
        })
    }

    /// 整页解码并裁切指定 Memory 页（0=第1页 `back0023` 25格，1=第2页 `back0024` 7格）全部已解锁缩略图。
    ///
    /// 内存预算红线：整页 `1024×768` 底图仅在函数内临时解码一次，按静态提取的 Top-Down 矩形
    /// 一次性切出该页全部 `160×120` 已解锁缩略图后立即 Drop 释放，绝不进入图像 LRU 或常驻显存。
    #[func]
    fn decode_memory_page_thumbs(&mut self, page_index: i32) -> Array<Dictionary> {
        self.guarded(Array::new(), |this| {
            let mut out = Array::new();
            let Some(sess) = this.session.as_ref() else {
                return out;
            };
            if page_index < 0 {
                return out;
            }
            let page_u8 = page_index as u8;
            let entries: Vec<&odn_core::MemoryEntry> = sess
                .catalog
                .memories
                .iter()
                .filter(|m| m.page == page_u8)
                .collect();
            if entries.is_empty() {
                return out;
            }
            let sheet_bg_id = entries[0].thumb_bg_id;
            let Ok(sheet) =
                decode_image_uncached(&sess.vfs, ImagePackKind::Background, sheet_bg_id as usize)
            else {
                return out;
            };

            for m in entries {
                let unlocked = m
                    .related_flags
                    .iter()
                    .any(|&f| sess.vm.global.is_gallery_or_memory_visible(0, f));
                if !unlocked {
                    continue;
                }
                if m.crop_w == 0 || m.crop_h == 0 || m.crop_w > 320 || m.crop_h > 240 {
                    continue;
                }
                if let Ok(tile) = sheet.crop_rect(m.crop_x, m.crop_y, m.crop_w, m.crop_h) {
                    let mut td = image_to_dict(&tile);
                    td.set("index", m.index as i32);
                    td.set("slot_index", m.slot_index as i32);
                    td.set("thumb_bg_id", m.thumb_bg_id as i32);
                    out.push(&td);
                }
            }
            // 函数结束即自动 Drop 临时 sheet（3 MiB），不留任何 LRU / 常驻内存
            out
        })
    }

    /// 读取指定 BGM（`data05.odn`）明文 Ogg 字节流。
    #[func]
    fn get_bgm_ogg(&mut self, bgm_id: i32) -> PackedByteArray {
        self.guarded(PackedByteArray::new(), |this| {
            let Some(sess) = this.session.as_ref() else {
                return PackedByteArray::new();
            };
            if bgm_id < 0 {
                return PackedByteArray::new();
            }
            match read_bgm_ogg(&sess.vfs, bgm_id as usize) {
                Ok(bytes) => PackedByteArray::from(bytes),
                Err(_) => PackedByteArray::new(),
            }
        })
    }

    /// 读取指定 SE（`data04.odn`）明文 Ogg 字节流（经 `<= 16 MiB` SE LRU）。
    #[func]
    fn get_se_ogg(&mut self, se_id: i32) -> PackedByteArray {
        self.guarded(PackedByteArray::new(), |this| {
            let Some(sess) = this.session.as_mut() else {
                return PackedByteArray::new();
            };
            if se_id < 0 {
                return PackedByteArray::new();
            }
            match sess.se_cache.get_or_load_se(&sess.vfs, se_id as usize) {
                Ok(bytes) => PackedByteArray::from(bytes),
                Err(_) => PackedByteArray::new(),
            }
        })
    }

    /// 读取单次 Voice（`snd/data00~05.odn`）明文 Ogg 字节流（零缓存，播完即释）。
    #[func]
    fn get_voice_ogg(&mut self, bank: i32, voice_id: i32) -> PackedByteArray {
        self.guarded(PackedByteArray::new(), |this| {
            let Some(sess) = this.session.as_ref() else {
                return PackedByteArray::new();
            };
            if bank < 0 || voice_id < 0 {
                return PackedByteArray::new();
            }
            match read_voice_ogg(&sess.vfs, bank as usize, voice_id as usize) {
                Ok(bytes) => PackedByteArray::from(bytes),
                Err(_) => PackedByteArray::new(),
            }
        })
    }

    /// 读取循环环境人声（BGCV）明文 Ogg 字节流。
    #[func]
    fn get_bgcv_ogg(&mut self, pack_path: GString, voice_id: i32) -> PackedByteArray {
        self.guarded(PackedByteArray::new(), |this| {
            let Some(sess) = this.session.as_ref() else {
                return PackedByteArray::new();
            };
            if voice_id < 0 {
                return PackedByteArray::new();
            }
            match read_bgcv_ogg(&sess.vfs, &pack_path.to_string(), voice_id as usize) {
                Ok(bytes) => PackedByteArray::from(bytes),
                Err(_) => PackedByteArray::new(),
            }
        })
    }

    /// 查找可选外置 `.ogv` 宣传视频路径（缺失返回空字符串，零报错）。
    #[func]
    fn resolve_optional_ogv(&mut self, movie_name: GString) -> GString {
        self.guarded(GString::new(), |this| {
            let Some(sess) = this.session.as_ref() else {
                return GString::new();
            };
            sess.vfs
                .resolve_optional_ogv(&movie_name.to_string())
                .map(|p| GString::from(p.to_string_lossy().as_ref()))
                .unwrap_or_default()
        })
    }

    /// 获取静态提取目录汇总计数（Gallery 236 / Memory 32 格 34 旗标 / Chart 137）。
    #[func]
    fn get_catalog_summary(&mut self) -> Dictionary {
        self.guarded(Dictionary::new(), |this| {
            let mut d = Dictionary::new();
            if let Some(sess) = this.session.as_ref() {
                d.set("gallery_groups", sess.catalog.gallery_groups.len() as i32);
                d.set("gallery_total_cgs", sess.catalog.gallery_total_cgs as i32);
                d.set("memory_count", sess.catalog.memories.len() as i32);
                d.set("memory_total_flags", sess.catalog.memory_total_flags as i32);
                d.set("memory_page_count", sess.catalog.memory_page_bgs.len() as i32);
                d.set("chart_node_count", sess.catalog.chart_nodes.len() as i32);
                d.set("story_chapter_count", sess.catalog.story_chapters.len() as i32);
            }
            d
        })
    }

    /// 获取 Gallery 分组与差分列表（遵循只读全解锁预览开关，绝不污染自然位图）。
    #[func]
    fn get_gallery_groups(&mut self) -> Array<Dictionary> {
        self.guarded(Array::new(), |this| {
            let mut out = Array::new();
            let Some(sess) = this.session.as_ref() else {
                return out;
            };
            for g in &sess.catalog.gallery_groups {
                let mut gd = Dictionary::new();
                gd.set("menu_id", g.menu_id as i32);
                gd.set("slot_index", g.slot_index as i32);
                gd.set("base_flag_id", g.base_flag_id as i32);
                let mut vars = Array::<Dictionary>::new();
                let mut any_unlocked = false;
                for v in &g.variants {
                    let unlocked = sess
                        .vm
                        .global
                        .is_gallery_or_memory_visible(v.flag_bank, v.flag_id);
                    if unlocked {
                        any_unlocked = true;
                    }
                    let mut vd = Dictionary::new();
                    vd.set("bg_id", v.bg_id as i32);
                    vd.set("flag_id", v.flag_id as i32);
                    vd.set("unlocked", unlocked);
                    vars.push(&vd);
                }
                gd.set("unlocked", any_unlocked);
                gd.set("variants", vars);
                out.push(&gd);
            }
            out
        })
    }

    /// 获取全部 32 格 Memory 回想目录（含页码、拼版底图、裁剪矩形、关联旗标与 3 合 1 分支标记）。
    #[func]
    fn get_memories(&mut self) -> Array<Dictionary> {
        self.guarded(Array::new(), |this| {
            let mut out = Array::new();
            let Some(sess) = this.session.as_ref() else {
                return out;
            };
            for m in &sess.catalog.memories {
                let mut md = Dictionary::new();
                md.set("index", m.index as i32);
                md.set("page", m.page as i32);
                md.set("menu_id", m.menu_id as i32);
                md.set("slot_index", m.slot_index as i32);
                md.set("flag_id", m.flag_id as i32);
                let mut rel_flags = PackedInt32Array::new();
                for &rf in &m.related_flags {
                    rel_flags.push(rf as i32);
                }
                md.set("related_flags", rel_flags);
                md.set("sysm_id", m.sysm_id as i32);
                md.set("script_id", m.script_id as i32);
                md.set("cp_id", m.cp_id as i32);
                md.set("thumb_bg_id", m.thumb_bg_id as i32);
                md.set("crop_x", m.crop_x as i32);
                md.set("crop_y", m.crop_y as i32);
                md.set("crop_w", m.crop_w as i32);
                md.set("crop_h", m.crop_h as i32);
                md.set("stage_bg_id", m.stage_bg_id as i32);
                md.set("title", m.title.as_str());
                md.set("has_followup_branches", !m.followup_branches.is_empty());
                let unlocked = m
                    .related_flags
                    .iter()
                    .any(|&f| sess.vm.global.is_gallery_or_memory_visible(0, f));
                md.set("unlocked", unlocked);
                out.push(&md);
            }
            out
        })
    }

    /// 获取 Chart 全部 137 个原始节点与主线可直跳章节图。
    #[func]
    fn get_chart_nodes(&mut self) -> Array<Dictionary> {
        self.guarded(Array::new(), |this| {
            let mut out = Array::new();
            let Some(sess) = this.session.as_ref() else {
                return out;
            };
            for n in &sess.catalog.chart_nodes {
                let mut nd = Dictionary::new();
                nd.set("menu_id", n.menu_id as i32);
                nd.set("x", n.x);
                nd.set("y", n.y);
                nd.set("w", n.w);
                nd.set("h", n.h);
                nd.set("node_id", n.node_id as i32);
                nd.set("flag_id", n.flag_id as i32);
                nd.set("link_target", n.link_target.map(|v| v as i32).unwrap_or(-1));
                nd.set(
                    "resolved_script_id",
                    n.resolved_script_id.map(|v| v as i32).unwrap_or(-1),
                );
                out.push(&nd);
            }
            out
        })
    }

    /// 获取主线可直跳章节列表（用于移动端流程图直跳）。
    #[func]
    fn get_story_chapters(&mut self) -> Array<Dictionary> {
        self.guarded(Array::new(), |this| {
            let mut out = Array::new();
            let Some(sess) = this.session.as_ref() else {
                return out;
            };
            for ch in &sess.catalog.story_chapters {
                let mut cd = Dictionary::new();
                cd.set("script_id", ch.script_id as i32);
                cd.set("title", ch.title.as_str());
                cd.set("thumb_bg_id", ch.thumb_bg_id.map(|v| v as i32).unwrap_or(-1));
                cd.set("is_ending", ch.is_ending);
                let visited = sess.vm.global.visited_scripts.contains(&ch.script_id)
                    || sess.vm.global.options.unlock_all_preview;
                cd.set("visited", visited);
                let mut nexts = PackedInt32Array::new();
                for &ns in &ch.next_scripts {
                    nexts.push(ns as i32);
                }
                cd.set("next_scripts", nexts);
                let mut menus = PackedInt32Array::new();
                for &mid in &ch.chart_menu_ids {
                    menus.push(mid as i32);
                }
                cd.set("chart_menu_ids", menus);
                cd.set("chart_node_count", ch.chart_node_count as i32);
                cd.set("has_inferred_counters", !ch.inferred_counters.is_empty());
                out.push(&cd);
            }
            out
        })
    }

    /// 读取当前全局系统选项。
    #[func]
    fn get_options(&mut self) -> Dictionary {
        self.guarded(Dictionary::new(), |this| {
            this.session
                .as_ref()
                .map(|s| options_to_dict(&s.vm.global.options))
                .unwrap_or_default()
        })
    }

    /// P1-4: 仅更新内存中的全局系统选项（不写磁盘，供滑块拖动期零 I/O 实时预览）。
    #[func]
    fn set_options_memory_only(&mut self, dict: Dictionary) -> bool {
        self.guarded(false, |this| {
            let Some(sess) = this.session.as_mut() else {
                return false;
            };
            apply_options_dict(&mut sess.vm.global.options, &dict);
            true
        })
    }

    /// 更新并持久化全局系统选项。
    #[func]
    fn set_options(&mut self, dict: Dictionary) -> bool {
        self.guarded(false, |this| {
            let Some(sess) = this.session.as_mut() else {
                return false;
            };
            apply_options_dict(&mut sess.vm.global.options, &dict);
            if let Err(e) = sess.save_store.save_global(&sess.vm.global) {
                this.set_err(e.to_string());
                return false;
            }
            true
        })
    }

    /// 保存至指定 JSON 存档槽位（0..64）。P1-3: 回想模式禁止覆盖常规存档。
    #[func]
    fn save_slot(&mut self, slot_index: i32) -> bool {
        self.guarded(false, |this| {
            let Some(sess) = this.session.as_mut() else {
                return false;
            };
            if sess.vm.memory_mode_cp.is_some() {
                this.set_err("回想模式中禁止保存常规存档");
                return false;
            }
            if slot_index < 0 {
                return false;
            }
            let snap = sess.vm.to_save_slot(now_timestamp_string());
            if let Err(e) = sess.save_store.save_slot(slot_index as usize, &snap) {
                this.set_err(e.to_string());
                return false;
            }
            let _ = sess.save_store.save_global(&sess.vm.global);
            true
        })
    }

    /// 读取指定 JSON 存档槽位。
    #[func]
    fn load_slot(&mut self, slot_index: i32) -> bool {
        self.guarded(false, |this| {
            let Some(sess) = this.session.as_mut() else {
                return false;
            };
            if slot_index < 0 {
                return false;
            }
            match sess.save_store.load_slot(slot_index as usize) {
                Ok(Some(data)) => match sess.vm.load_save_slot(&data) {
                    Ok(()) => {
                        sess.last_yield = if let Some(ch) = sess.vm.stage.pending_choice.clone() {
                            Some(VmYield::WaitChoice(ch))
                        } else {
                            Some(VmYield::WaitClick)
                        };
                        true
                    }
                    Err(e) => {
                        this.set_err(e.to_string());
                        false
                    }
                },
                Ok(None) => false,
                Err(e) => {
                    this.set_err(e.to_string());
                    false
                }
            }
        })
    }

    /// 快速存档（Q.Save）。P1-3: 回想模式禁止覆盖快速存档。
    #[func]
    fn save_quick(&mut self) -> bool {
        self.guarded(false, |this| {
            let Some(sess) = this.session.as_mut() else {
                return false;
            };
            if sess.vm.memory_mode_cp.is_some() {
                this.set_err("回想模式中禁止覆盖快速存档");
                return false;
            }
            let snap = sess.vm.to_save_slot(now_timestamp_string());
            if let Err(e) = sess.save_store.save_quick(&snap) {
                this.set_err(e.to_string());
                return false;
            }
            let _ = sess.save_store.save_global(&sess.vm.global);
            true
        })
    }

    /// 快速读档（Q.Load）。
    #[func]
    fn load_quick(&mut self) -> bool {
        self.guarded(false, |this| {
            let Some(sess) = this.session.as_mut() else {
                return false;
            };
            match sess.save_store.load_quick() {
                Ok(Some(data)) => match sess.vm.load_save_slot(&data) {
                    Ok(()) => {
                        sess.last_yield = if let Some(ch) = sess.vm.stage.pending_choice.clone() {
                            Some(VmYield::WaitChoice(ch))
                        } else {
                            Some(VmYield::WaitClick)
                        };
                        true
                    }
                    Err(e) => {
                        this.set_err(e.to_string());
                        false
                    }
                },
                Ok(None) => false,
                Err(e) => {
                    this.set_err(e.to_string());
                    false
                }
            }
        })
    }

    /// 是否存在快速存档。
    #[func]
    fn has_quick_save(&mut self) -> bool {
        self.guarded(false, |this| {
            this.session
                .as_ref()
                .and_then(|s| s.save_store.load_quick().ok())
                .flatten()
                .is_some()
        })
    }

    /// 删除指定普通存档槽位（0..64）。
    #[func]
    fn delete_slot(&mut self, slot_index: i32) -> bool {
        self.guarded(false, |this| {
            let Some(sess) = this.session.as_mut() else {
                return false;
            };
            if slot_index < 0 {
                return false;
            }
            match sess.save_store.delete_slot(slot_index as usize) {
                Ok(removed) => removed,
                Err(e) => {
                    this.set_err(e.to_string());
                    false
                }
            }
        })
    }

    /// 一键恢复默认设置并落盘 `global.json`。
    #[func]
    fn reset_options_default(&mut self) -> bool {
        self.guarded(false, |this| {
            let Some(sess) = this.session.as_mut() else {
                return false;
            };
            sess.vm.global.options = GameOptions::default();
            if let Err(e) = sess.save_store.save_global(&sess.vm.global) {
                this.set_err(e.to_string());
                return false;
            }
            true
        })
    }

    /// 返回严格的自然解锁计数（不受只读全解锁预览开关影响，供审计与面板显示）。
    #[func]
    fn get_natural_unlock_counts(&mut self) -> Dictionary {
        self.guarded(Dictionary::new(), |this| {
            let mut d = Dictionary::new();
            if let Some(sess) = this.session.as_ref() {
                let (g0, g1) = sess.catalog.gallery_flag_range;
                let (m0, m1) = sess.catalog.memory_flag_range;
                let nat_cg = sess.vm.global.natural_omake_flags[0]
                    .range(g0..=g1)
                    .count();
                let nat_mem = sess.vm.global.natural_omake_flags[0]
                    .range(m0..=m1)
                    .count();
                let total_mem_flags = sess.catalog.memory_total_flags;
                let mem_pct = if total_mem_flags > 0 {
                    (nat_mem * 100) / total_mem_flags
                } else {
                    0
                };
                let nat_mem_grids = sess
                    .catalog
                    .memories
                    .iter()
                    .filter(|m| {
                        m.related_flags
                            .iter()
                            .any(|&f| sess.vm.global.is_naturally_unlocked(0, f))
                    })
                    .count();
                d.set("natural_cg_count", nat_cg as i32);
                d.set("natural_memory_count", nat_mem as i32);
                d.set("total_cg_count", sess.catalog.gallery_total_cgs as i32);
                d.set("total_memory_count", total_mem_flags as i32);
                d.set("memory_grid_count", sess.catalog.memories.len() as i32);
                d.set("natural_memory_grid_count", nat_mem_grids as i32);
                d.set("memory_completion_percent", mem_pct as i32);
                d.set("preview_enabled", sess.vm.global.options.unlock_all_preview);
            }
            d
        })
    }

    /// 列出所有已有常规存档槽位摘要。
    #[func]
    fn list_save_slots(&mut self) -> Array<Dictionary> {
        self.guarded(Array::new(), |this| {
            let mut out = Array::new();
            let Some(sess) = this.session.as_ref() else {
                return out;
            };
            if let Ok(list) = sess.save_store.list_slot_summaries() {
                for s in list {
                    let mut d = Dictionary::new();
                    d.set("slot_index", s.slot_index as i32);
                    d.set("saved_at", s.saved_at.as_str());
                    d.set("chapter_title", s.chapter_title.as_str());
                    d.set("preview_text", s.preview_text.as_str());
                    d.set("thumb_bg_id", s.thumb_bg_id.map(|v| v as i32).unwrap_or(-1));
                    d.set("script_id", s.script_id as i32);
                    out.push(&d);
                }
            }
            out
        })
    }
}
