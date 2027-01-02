//! Architecture: PL-BERT, text encoder, prosody predictor, ISTFTNet decoder.

mod albert;
mod config;
mod decoder;
mod english_g2p;
mod espeak_compat;
mod g2p;
mod model;
mod phonemizer;
mod prosody;
mod text_encoder;
mod text_normalization;

pub use model::{KokoroModel, Voice};
