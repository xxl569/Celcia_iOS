//! `odn_core` 统一错误与结果类型。

use thiserror::Error;

/// `odn_core` 全模块统一错误枚举。
#[derive(Debug, Error)]
pub enum OdnError {
    /// I/O 错误。
    #[error("I/O 错误: {0}")]
    Io(#[from] std::io::Error),

    /// 缺少必要的外置游戏资产文件。
    #[error("缺少外置资产文件: {0}")]
    MissingAsset(String),

    /// VFS 封包索引或边界异常。
    #[error("ODN 封包格式异常 ({archive}): {detail}")]
    InvalidArchive { archive: String, detail: String },

    /// 请求的封包条目不存在。
    #[error("封包 {archive} 中不存在条目: {entry}")]
    EntryNotFound { archive: String, entry: String },

    /// 图像 RLE 解码失败。
    #[error("图像 RLE 解码失败 ({entry}): {detail}")]
    ImageDecode { entry: String, detail: String },

    /// 音频校验或读取失败。
    #[error("音频资产异常 ({entry}): {detail}")]
    AudioInvalid { entry: String, detail: String },

    /// `uif_config.json` 解析失败。
    #[error("uif_config.json 解析失败: {0}")]
    UifConfigInvalid(String),

    /// 脚本语法解析或未知指令错误。
    #[error("脚本解析异常 ({script}:{line}): {detail}")]
    ScriptParse {
        script: String,
        line: usize,
        detail: String,
    },

    /// VM 运行时状态错误。
    #[error("VM 运行时错误: {0}")]
    VmRuntime(String),

    /// 存读档或 Flag.odn 序列化错误。
    #[error("存档数据异常: {0}")]
    SaveError(String),
}

/// `odn_core` 统一结果别名。
pub type OdnResult<T> = Result<T, OdnError>;
