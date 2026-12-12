//! 文本解码、`uif_config.json` 容错解析（897 字 CP932 → 简体中文映射）、消息控制符与角色名映射。

use std::collections::HashMap;

use encoding_rs::SHIFT_JIS;
use serde::Deserialize;

use crate::error::{OdnError, OdnResult};
use crate::vfs::GameVfs;

#[derive(Debug, Deserialize)]
struct UifRoot {
    character_substitution: Option<UifCharSub>,
    window_manager: Option<UifWindowMgr>,
}

#[derive(Debug, Deserialize)]
struct UifCharSub {
    enable: Option<bool>,
    source_characters: String,
    target_characters: String,
}

#[derive(Debug, Deserialize)]
struct UifWindowMgr {
    overwrite_title: Option<String>,
}

/// 容错截取文本中第一个完整平衡的 JSON 对象（兼容 `uif_config.json` 末尾多出 `}` 的实证问题）。
pub fn extract_first_json_object(raw: &str) -> OdnResult<&str> {
    let trimmed = raw.trim_start_matches('\u{feff}').trim();
    let start = trimmed
        .find('{')
        .ok_or_else(|| OdnError::UifConfigInvalid("未找到 JSON 起始 '{'".to_string()))?;

    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for (idx, ch) in trimmed[start..].char_indices() {
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match ch {
            '"' => in_string = true,
            '{' => depth += 1,
            '}' => {
                if depth == 0 {
                    return Err(OdnError::UifConfigInvalid("JSON 大括号不匹配".to_string()));
                }
                depth -= 1;
                if depth == 0 {
                    return Ok(&trimmed[start..start + idx + ch.len_utf8()]);
                }
            }
            _ => {}
        }
    }
    Err(OdnError::UifConfigInvalid("JSON 对象未闭合".to_string()))
}

/// CP932 + `uif_config.json` 897 对字符替换解码器。
#[derive(Debug, Clone)]
pub struct TextDecoder {
    sub_map: HashMap<char, char>,
    window_title: Option<String>,
}

impl Default for TextDecoder {
    fn default() -> Self {
        Self {
            sub_map: HashMap::new(),
            window_title: None,
        }
    }
}

impl TextDecoder {
    /// 创建空替换表解码器（仅执行 CP932 解码）。
    pub fn passthrough() -> Self {
        Self::default()
    }

    /// 从 `uif_config.json` 字符串构建解码器（自动容错末尾多余 `}`）。
    pub fn from_uif_json(raw_json: &str) -> OdnResult<Self> {
        let valid_slice = extract_first_json_object(raw_json)?;
        let parsed: UifRoot = serde_json::from_str(valid_slice)
            .map_err(|e| OdnError::UifConfigInvalid(e.to_string()))?;

        let mut sub_map = HashMap::new();
        if let Some(sub) = parsed.character_substitution {
            if sub.enable.unwrap_or(true) {
                let srcs: Vec<char> = sub.source_characters.chars().collect();
                let dsts: Vec<char> = sub.target_characters.chars().collect();
                if srcs.len() != dsts.len() {
                    return Err(OdnError::UifConfigInvalid(format!(
                        "source_characters ({}) 与 target_characters ({}) 长度不一致",
                        srcs.len(),
                        dsts.len()
                    )));
                }
                sub_map.reserve(srcs.len());
                for (s, d) in srcs.into_iter().zip(dsts.into_iter()) {
                    sub_map.insert(s, d);
                }
            }
        }

        let window_title = parsed.window_manager.and_then(|w| w.overwrite_title);
        Ok(Self {
            sub_map,
            window_title,
        })
    }

    /// 从外置 `GameVfs` 加载 `uif_config.json`（缺失时安全降级为纯 CP932）。
    pub fn from_vfs(vfs: &GameVfs) -> OdnResult<Self> {
        match vfs.read_uif_config_str()? {
            Some(raw) => Self::from_uif_json(&raw),
            None => Ok(Self::passthrough()),
        }
    }

    /// 已装载的字符替换对总数（实证为 897）。
    #[inline]
    pub fn substitution_count(&self) -> usize {
        self.sub_map.len()
    }

    /// `uif_config.json` 中的汉化窗口标题（若有）。
    #[inline]
    pub fn window_title(&self) -> Option<&str> {
        self.window_title.as_deref()
    }

    /// 将原始 CP932 字节切片解码并执行 1:1 简中映射。
    pub fn decode_cp932(&self, raw: &[u8]) -> String {
        let (cow, _, _) = SHIFT_JIS.decode(raw);
        self.apply_substitution(&cow)
    }

    /// 对已解码的 UTF-8 字符串执行字符替换映射。
    pub fn apply_substitution(&self, s: &str) -> String {
        if self.sub_map.is_empty() {
            return s.to_string();
        }
        let mut out = String::with_capacity(s.len());
        for ch in s.chars() {
            if let Some(&mapped) = self.sub_map.get(&ch) {
                out.push(mapped);
            } else {
                out.push(ch);
            }
        }
        out
    }
}

/// 解析 VALKYRIA ODN 消息控制符（`/s` 换行，`/r` 换行；去除行首首个 `/s` 控制前缀）。
///
/// 实证统计：`data03.odn` 中 `SetMessage` 仅含 `/s`（7,388 次）与 `/r`（1 次）。
/// 行首 `/s` 在原引擎中表示旁白缩进/首行复位，句中 `/s` 与 `/r` 表示显式换行。
pub fn format_message_text(raw: &str) -> String {
    let trimmed_leading = raw.strip_prefix("/s").unwrap_or(raw);
    trimmed_leading
        .replace("/s", "\n")
        .replace("/r", "\n")
}

/// 根据 `SetNameWindow(name_id, 0)` 的角色编号返回简体中文高清名牌文本。
///
/// `name_id == 0` 表示旁白/无名框，返回空字符串 `""`。
/// 该映射用于设置页「原版名框图 / 简体中文高清名牌」实时切换模式，
/// 默认模式仍使用 `data08.odn` 原版名框贴图。
pub fn character_display_name(name_id: u32) -> &'static str {
    match name_id {
        0 => "",
        1 => "露琪丝",
        2 => "塞尔西娅",
        3 => "艾修",
        4 => "菲奥伦",
        5 => "？？？",
        6 => "魔族",
        7 => "艾修・菲奥伦",
        8 => "全员",
        9 => "少女",
        10 => "女",
        11 => "镇上女孩",
        12 => "女１",
        13 => "女２",
        14 => "女３",
        15 => "女４",
        16 => "女５",
        17 => "伊尔维娅",
        18 => "食人魔",
        19 => "食人魔１",
        20 => "食人魔２",
        21 => "兽人",
        22 => "奥尔奥加",
        23 => "石像鬼",
        24 => "哥布林",
        25 => "狗头人",
        26 => "塞妮娅",
        27 => "佛瑞斯特瓦尔王",
        28 => "蜥蜴人",
        29 => "卫兵",
        30 => "居民１",
        31 => "居民２",
        32 => "居民３",
        33 => "小龙",
        34 => "圣骑士１",
        35 => "圣骑士２",
        36 => "圣骑士团",
        37 => "圣骑士团员",
        38 => "男",
        39 => "男１",
        40 => "男２",
        41 => "男３",
        42 => "男４",
        43 => "男５",
        44 => "长老",
        45 => "副团长",
        46 => "士兵１",
        47 => "士兵２",
        48 => "士兵３",
        49 => "士兵４",
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uif_config_tolerates_extra_trailing_brace() {
        let broken = r#"{
            "character_substitution": {
                "enable": true,
                "source_characters": "鸙鶴",
                "target_characters": "纯构"
            }
        }
        }"#;
        let dec = TextDecoder::from_uif_json(broken).unwrap();
        assert_eq!(dec.substitution_count(), 2);
        assert_eq!(dec.apply_substitution("本故事鸙属虚鶴"), "本故事纯属虚构");
    }

    #[test]
    fn message_control_codes_format_cleanly() {
        assert_eq!(
            format_message_text("/s「总计一百二十八名！/s自魔王讨伐归来，凯旋！」"),
            "「总计一百二十八名！\n自魔王讨伐归来，凯旋！」"
        );
        assert_eq!(format_message_text("第一行/r第二行"), "第一行\n第二行");
    }
}
