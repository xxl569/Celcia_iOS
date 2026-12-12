//! `odn_core` — 《圣骑士塞尔西娅 ～恶毒的公主～》（VALKYRIA ODN）纯 Rust 确定性核心引擎。
//!
//! 严格零 Godot 依赖，涵盖：
//! - 大小写无关只读 VFS（`memmap2` 零拷贝 16B/24B 封包 + 全文件递减 XOR 脚本解密）
//! - 无头 RLE 同步解码（BGR24/BGRA32 → RGBA8）与 `<= 48 MiB` LRU（含后台压降至 `<= 16 MiB` 接口）
//! - `uif_config.json` 容错解析与 897 对 CP932 → 简体中文 1:1 映射及角色高清名牌表
//! - 原版 `Flag.odn` 只读导入（已读位图 `XOR 0x90` + 三银行 OmakeFlag 递增 `XOR (0x52+k)`）
//! - 全部 53 指令确定性主线 VM（JSON 存读档、50~100 步 Rollback 快照、回想模式）
//! - 外置 `data02.odn` / `data06.odn` / `data03.odn` 静态目录提取器（Gallery 236 CG / Memory 34 回想 / Chart 137 节点）

pub mod audio;
pub mod catalog;
pub mod error;
pub mod flag;
pub mod image;
pub mod lru;
pub mod save;
pub mod script;
pub mod stage;
pub mod text;
pub mod vfs;
pub mod vm;

pub use audio::{is_valid_ogg, read_bgcv_ogg, read_bgm_ogg, read_voice_ogg, OggBlob, SeAudioCache};
pub use catalog::{
    ChartRawNode, GalleryCgVariant, GalleryGroup, MemoryEntry, MemoryFollowupBranch, StaticCatalog,
    StoryChapterNode,
};
pub use error::{OdnError, OdnResult};
pub use flag::{OriginalFlagData, ORIGINAL_FLAG_ODN_LEN};
pub use image::{
    decode_image_uncached, decode_rle_to_rgba, ImageCache, ImageKey, ImagePackKind, RgbaImage,
    NAME_WINDOW_ANCHOR_X, NAME_WINDOW_ANCHOR_Y, NAME_WINDOW_HEIGHT, NAME_WINDOW_WIDTH,
    STAGE_HEIGHT, STAGE_WIDTH,
};
pub use lru::{
    ByteLruCache, ByteSized, IMAGE_LRU_BACKGROUND_BYTES, IMAGE_LRU_MAX_BYTES, SE_LRU_MAX_BYTES,
};
pub use save::{
    GameOptions, GlobalProgress, JsonSaveStore, NamePlateStyle, SaveSlotData, SaveSlotSummary,
    MAX_SAVE_SLOTS, SAVE_FORMAT_VERSION,
};
pub use script::{
    load_and_audit_all_scripts, OdnCommand, ParsedScript, ScriptAuditReport, ScriptItem,
};
pub use stage::{
    BacklogEntry, CharaSlotState, DirtyFlags, PendingChoice, RollbackBuffer, RollbackSnapshot,
    ScreenEffect, StageState, CHARA_SLOT_COUNT, DEFAULT_ROLLBACK_CAPACITY,
};
pub use text::{
    character_display_name, extract_first_json_object, format_message_text, TextDecoder,
};
pub use vfs::{
    decrypt_xor_descending, normalize_rel_path, DecryptedOdn16, GameVfs, MappedOdn16, MappedOdn24,
    OdnEntry,
};
pub use vm::{DryRunStats, OdnVm, VmYield};
