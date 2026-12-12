//! VALKYRIA ODN 无头 RLE 同步图像解码器与轻量级 `<= 48 MiB` LRU 缓存。
//!
//! 实证格式规范：
//! - 压缩流：循环读 1 字节 `flag`，按 LSB `bit 0..7` 处理：
//!   - `bit == 0`：读取 1 像素（`bpp = 3` BGR 或 `bpp = 4` BGRA），直接转 RGBA8 写入 1 次；
//!   - `bit == 1`：读取 1 像素 + 大端 `u16 cnt`，重复写入 `cnt + 1` 次。
//! - 扫描方向：Windows DIB **Bottom-Up**（解码写入 RGBA8 缓冲时直接按行翻转为 Top-Down，零额外拷贝）。
//! - 尺寸约定：
//!   - `data00.odn`（背景/CG，289 张）：`1024 × 768` BGR24
//!   - `data01.odn`（立绘，176 张）：`1024 × 768` BGRA32
//!   - `data07.odn`（系统 UI/特效，35 张）：34 张 `1024 × 768` BGR24 + `data0033` 6B 占位（`256 × 256`）
//!   - `data08.odn`（角色名框，52 张）：`400 × 200` BGRA32

use crate::error::{OdnError, OdnResult};
use crate::lru::{ByteLruCache, ByteSized, IMAGE_LRU_BACKGROUND_BYTES, IMAGE_LRU_MAX_BYTES};
use crate::vfs::GameVfs;

/// 标准舞台宽度。
pub const STAGE_WIDTH: u32 = 1024;
/// 标准舞台高度。
pub const STAGE_HEIGHT: u32 = 768;
/// 角色名框贴图宽度（`data08.odn`）。
pub const NAME_WINDOW_WIDTH: u32 = 400;
/// 角色名框贴图高度（`data08.odn`）。
pub const NAME_WINDOW_HEIGHT: u32 = 200;
/// 角色名框默认锚点 X（来自 `sysm0000` `%SetNameSystem`）。
pub const NAME_WINDOW_ANCHOR_X: i32 = 90;
/// 角色名框默认锚点 Y（来自 `sysm0000` `%SetNameSystem`）。
pub const NAME_WINDOW_ANCHOR_Y: i32 = 425;

/// 图像所属封包分类。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ImagePackKind {
    /// `data00.odn`：背景/CG (`1024×768` BGR24)
    Background,
    /// `data01.odn`：立绘 (`1024×768` BGRA32)
    Character,
    /// `data07.odn`：系统 UI/特效 (`1024×768` BGR24 + `data0033` 占位)
    SystemUi,
    /// `data08.odn`：角色名框 (`400×200` BGRA32)
    NameWindow,
}

/// 缓存键。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ImageKey {
    pub kind: ImagePackKind,
    pub index: u32,
}

/// 解码后的 RGBA8 图像（可直接上传 Godot `Image.create_from_data(..., FORMAT_RGBA8)`）。
#[derive(Debug, Clone)]
pub struct RgbaImage {
    pub width: u32,
    pub height: u32,
    /// 长度恒等于 `width * height * 4`，紧密排列 RGBA8。
    pub rgba: Vec<u8>,
}

impl RgbaImage {
    /// 生成指定尺寸的纯色 RGBA8 图像（用于越界兜底或黑屏占位）。
    pub fn solid(width: u32, height: u32, r: u8, g: u8, b: u8, a: u8) -> Self {
        let pixels = (width as usize) * (height as usize);
        let mut rgba = Vec::with_capacity(pixels * 4);
        for _ in 0..pixels {
            rgba.extend_from_slice(&[r, g, b, a]);
        }
        Self {
            width,
            height,
            rgba,
        }
    }

    /// 最近邻快速缩放到指定尺寸（用于 Gallery 缩略图 ≤ `320×240` 预算控制）。
    pub fn resize_nearest(&self, dst_w: u32, dst_h: u32) -> Self {
        if dst_w == 0 || dst_h == 0 || self.width == 0 || self.height == 0 {
            return Self::solid(dst_w.max(1), dst_h.max(1), 0, 0, 0, 255);
        }
        let mut out = vec![0u8; (dst_w as usize) * (dst_h as usize) * 4];
        let sw = self.width as usize;
        let sh = self.height as usize;
        let dw = dst_w as usize;
        let dh = dst_h as usize;
        for y in 0..dh {
            let sy = y * sh / dh;
            let src_row = sy * sw * 4;
            let dst_row = y * dw * 4;
            for x in 0..dw {
                let sx = x * sw / dw;
                let s_off = src_row + sx * 4;
                let d_off = dst_row + x * 4;
                out[d_off..d_off + 4].copy_from_slice(&self.rgba[s_off..s_off + 4]);
            }
        }
        Self {
            width: dst_w,
            height: dst_h,
            rgba: out,
        }
    }

    /// 按 Top-Down 像素坐标安全裁切子矩形（严格校验边界，绝不越界 panic）。
    pub fn crop_rect(&self, x: u32, y: u32, w: u32, h: u32) -> OdnResult<Self> {
        let x_end = x.checked_add(w).ok_or_else(|| OdnError::ImageDecode {
            entry: "crop_rect".to_string(),
            detail: "裁剪 X 坐标溢出".to_string(),
        })?;
        let y_end = y.checked_add(h).ok_or_else(|| OdnError::ImageDecode {
            entry: "crop_rect".to_string(),
            detail: "裁剪 Y 坐标溢出".to_string(),
        })?;
        if w == 0 || h == 0 || x_end > self.width || y_end > self.height {
            return Err(OdnError::ImageDecode {
                entry: "crop_rect".to_string(),
                detail: format!(
                    "裁剪矩形 ({}, {}, {}, {}) 超出图像边界 {}x{}",
                    x, y, w, h, self.width, self.height
                ),
            });
        }
        let sw = self.width as usize;
        let cw = w as usize;
        let ch = h as usize;
        let sx = x as usize;
        let sy = y as usize;
        let row_bytes = cw * 4;
        let mut out = vec![0u8; cw * ch * 4];
        for row in 0..ch {
            let src_off = ((sy + row) * sw + sx) * 4;
            let dst_off = row * row_bytes;
            out[dst_off..dst_off + row_bytes]
                .copy_from_slice(&self.rgba[src_off..src_off + row_bytes]);
        }
        Ok(Self {
            width: w,
            height: h,
            rgba: out,
        })
    }
}

impl ByteSized for RgbaImage {
    #[inline]
    fn byte_size(&self) -> usize {
        self.rgba.len()
    }
}

/// 解码无头 RLE 流为紧密 Top-Down RGBA8（BGR24 → RGBA8，Alpha 固定 255；BGRA32 → RGBA8）。
///
/// 原版 VALKYRIA ODN 全系图像封包（`data00`/`data01`/`data07`/`data08`）均为 Windows DIB
/// Bottom-Up 行序，本函数在解码写入阶段直接按 `dst_row = height - 1 - src_row` 定位目标行，
/// 一次完成通道翻转与垂直翻转，零二次遍历与额外内存拷贝。
pub fn decode_rle_to_rgba(
    entry_label: &str,
    src: &[u8],
    width: u32,
    height: u32,
    bpp: usize,
) -> OdnResult<RgbaImage> {
    if bpp != 3 && bpp != 4 {
        return Err(OdnError::ImageDecode {
            entry: entry_label.to_string(),
            detail: format!("不支持的像素位深 bpp={}", bpp),
        });
    }
    let w = width as usize;
    let h = height as usize;
    let total_pixels = w
        .checked_mul(h)
        .ok_or_else(|| OdnError::ImageDecode {
            entry: entry_label.to_string(),
            detail: "图像尺寸乘法溢出".to_string(),
        })?;
    let mut out = vec![0u8; total_pixels * 4];
    let mut in_pos = 0usize;
    let mut out_px = 0usize;
    let mut src_row = 0usize;
    let mut col = 0usize;
    let src_len = src.len();

    while in_pos < src_len && out_px < total_pixels {
        let flag = src[in_pos];
        in_pos += 1;

        for bit in 0..8 {
            if in_pos >= src_len || out_px >= total_pixels {
                break;
            }
            if in_pos + bpp > src_len {
                return Err(OdnError::ImageDecode {
                    entry: entry_label.to_string(),
                    detail: format!(
                        "RLE 像素数据提前截断: in_pos={}, src_len={}, out_px={}/{}",
                        in_pos, src_len, out_px, total_pixels
                    ),
                });
            }
            let b = src[in_pos];
            let g = src[in_pos + 1];
            let r = src[in_pos + 2];
            let a = if bpp == 4 { src[in_pos + 3] } else { 255 };
            in_pos += bpp;

            let is_run = ((flag >> bit) & 1) != 0;
            let count = if is_run {
                if in_pos + 2 > src_len {
                    return Err(OdnError::ImageDecode {
                        entry: entry_label.to_string(),
                        detail: format!(
                            "RLE 重复计数提前截断: in_pos={}, src_len={}",
                            in_pos, src_len
                        ),
                    });
                }
                let cnt = u16::from_be_bytes([src[in_pos], src[in_pos + 1]]) as usize;
                in_pos += 2;
                cnt + 1
            } else {
                1
            };

            let write_count = count.min(total_pixels - out_px);
            let pixel = [r, g, b, a];
            let mut rem = write_count;
            while rem > 0 {
                let take = rem.min(w - col);
                let dst_row = h - 1 - src_row;
                let mut dst = (dst_row * w + col) * 4;
                for _ in 0..take {
                    out[dst..dst + 4].copy_from_slice(&pixel);
                    dst += 4;
                }
                col += take;
                if col == w {
                    col = 0;
                    src_row += 1;
                }
                rem -= take;
            }
            out_px += write_count;
        }
    }

    if out_px != total_pixels {
        return Err(OdnError::ImageDecode {
            entry: entry_label.to_string(),
            detail: format!(
                "解码像素数不匹配: 期望 {} ({}x{}), 实际 {} (已消费 {}/{} 字节)",
                total_pixels, width, height, out_px, in_pos, src_len
            ),
        });
    }

    Ok(RgbaImage {
        width,
        height,
        rgba: out,
    })
}

/// 根据封包类别与条目索引直接同步解码单张图像（无缓存，适合多线程并行扫雷验真）。
pub fn decode_image_uncached(
    vfs: &GameVfs,
    kind: ImagePackKind,
    index: usize,
) -> OdnResult<RgbaImage> {
    match kind {
        ImagePackKind::Background => {
            let raw = vfs.bg_pack.get_bytes_by_index(index)?;
            let label = format!("data00:#{}", index);
            decode_rle_to_rgba(&label, raw, STAGE_WIDTH, STAGE_HEIGHT, 3)
        }
        ImagePackKind::Character => {
            let raw = vfs.chara_pack.get_bytes_by_index(index)?;
            let label = format!("data01:#{}", index);
            decode_rle_to_rgba(&label, raw, STAGE_WIDTH, STAGE_HEIGHT, 4)
        }
        ImagePackKind::SystemUi => {
            let raw = vfs.ui_pack.get_bytes_by_index(index)?;
            let label = format!("data07:#{}", index);
            // 特殊兼容 data07.odn 的 data0033：6 字节 RLE 占位，展开为 65,536 像素 (256x256)
            if raw.len() == 6 {
                decode_rle_to_rgba(&label, raw, 256, 256, 3)
            } else {
                decode_rle_to_rgba(&label, raw, STAGE_WIDTH, STAGE_HEIGHT, 3)
            }
        }
        ImagePackKind::NameWindow => {
            let raw = vfs.name_pack.get_bytes_by_index(index)?;
            let label = format!("data08:#{}", index);
            decode_rle_to_rgba(&label, raw, NAME_WINDOW_WIDTH, NAME_WINDOW_HEIGHT, 4)
        }
    }
}

/// 同步图像解码缓存（默认上限严格 `<= 48 MiB`，后台可一键压降至 `<= 16 MiB`）。
pub struct ImageCache {
    lru: ByteLruCache<ImageKey, RgbaImage>,
}

impl Default for ImageCache {
    fn default() -> Self {
        Self::new(IMAGE_LRU_MAX_BYTES)
    }
}

impl ImageCache {
    /// 创建指定字节预算上限的图像 LRU 缓存（自动钳制不超过 `48 MiB` 硬上限）。
    pub fn new(max_bytes: usize) -> Self {
        Self {
            lru: ByteLruCache::new(max_bytes.min(IMAGE_LRU_MAX_BYTES)),
        }
    }

    /// 当前缓存字节占用。
    #[inline]
    pub fn current_bytes(&self) -> usize {
        self.lru.current_bytes()
    }

    /// 缓存上限字节数。
    #[inline]
    pub fn max_bytes(&self) -> usize {
        self.lru.max_bytes()
    }

    /// 缓存条目数。
    #[inline]
    pub fn len(&self) -> usize {
        self.lru.len()
    }

    /// 是否为空。
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.lru.is_empty()
    }

    /// 命中/未命中/驱逐统计。
    #[inline]
    pub fn stats(&self) -> (u64, u64, u64) {
        self.lru.stats()
    }

    /// 同步获取图像（优先命中 LRU，未命中时即时解码并按 `<= 48 MiB` 预算写入）。
    pub fn get_or_decode(
        &mut self,
        vfs: &GameVfs,
        kind: ImagePackKind,
        index: usize,
    ) -> OdnResult<&RgbaImage> {
        let key = ImageKey {
            kind,
            index: index as u32,
        };
        if self.lru.peek(&key).is_some() {
            return Ok(self.lru.get(&key).expect("peek succeeded"));
        }
        let img = decode_image_uncached(vfs, kind, index)?;
        self.lru.insert(key, img);
        self.lru.get(&key).ok_or_else(|| OdnError::ImageDecode {
            entry: format!("{:?}:#{}", kind, index),
            detail: "单张图像超过 LRU 最大预算上限".to_string(),
        })
    }

    /// 响应 iOS `NOTIFICATION_APPLICATION_PAUSED` / `NOTIFICATION_OS_MEMORY_WARNING`：
    /// 立即驱逐旧条目将缓存压降至 `<= 16 MiB`。
    pub fn trim_for_background(&mut self) -> usize {
        self.lru.trim_to_bytes(IMAGE_LRU_BACKGROUND_BYTES)
    }

    /// 压缩至自定义字节上限。
    pub fn trim_to_bytes(&mut self, target_bytes: usize) -> usize {
        self.lru.trim_to_bytes(target_bytes)
    }

    /// 清空全部缓存。
    pub fn clear(&mut self) {
        self.lru.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rle_decoder_handles_mixed_literal_and_run_bgr24() {
        // 4 个像素 (2x2)，Windows DIB Bottom-Up 输入：
        // src_row 0 (底行): px0 = BGR(10, 20, 30) -> RGBA(30, 20, 10, 255), px1 = BGR(1, 2, 3) -> RGBA(3, 2, 1, 255)
        // src_row 1 (顶行): px2, px3 = BGR(1, 2, 3) -> RGBA(3, 2, 1, 255)
        // 垂直翻转为 Top-Down 后：
        // dst_row 0 (顶行): (3,2,1,255), (3,2,1,255)
        // dst_row 1 (底行): (30,20,10,255), (3,2,1,255)
        let stream = [
            0b0000_0010u8,
            10, 20, 30, // literal -> src_row 0, col 0 -> dst_row 1, col 0
            1, 2, 3, 0x00, 0x02, // run 3 times -> (src 0,1), (src 1,0), (src 1,1)
        ];
        let img = decode_rle_to_rgba("unit_bgr24", &stream, 2, 2, 3).unwrap();
        assert_eq!(img.rgba.len(), 16);
        assert_eq!(&img.rgba[0..4], &[3, 2, 1, 255]);
        assert_eq!(&img.rgba[4..8], &[3, 2, 1, 255]);
        assert_eq!(&img.rgba[8..12], &[30, 20, 10, 255]);
        assert_eq!(&img.rgba[12..16], &[3, 2, 1, 255]);
    }
}
