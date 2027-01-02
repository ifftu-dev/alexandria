use thiserror::Error;

#[derive(Error, Debug)]
pub enum TtsError {
    #[error("voice model configuration: {0}")]
    ConfigError(String),
    #[error("voice model: {0}")]
    ComputeError(#[from] candle_core::Error),
    #[error("cannot say this text: {0}")]
    TokenizerError(String),
    #[error("unknown voice: {0}")]
    UnknownVoice(String),
    #[error("voice files: {0}")]
    IoError(#[from] std::io::Error),
    #[error("voice model configuration: {0}")]
    JsonError(#[from] serde_json::Error),
    #[error("voice model: {0}")]
    ModelError(String),
}

pub type TtsResult<T> = Result<T, TtsError>;
