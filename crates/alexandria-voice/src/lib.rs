//! Speech on the CPU with the Kokoro-82M model, for Studio's lesson videos.
//!
//! The model, its phonemiser and its dictionaries come from any-tts 0.2.0,
//! trimmed to Kokoro and to the languages Alexandria offers it in. See
//! `../VENDORING.md`.

mod error;
mod kokoro;
mod layers;

pub use error::{TtsError, TtsResult};
pub use kokoro::{KokoroModel, Voice};

pub const SAMPLE_RATE: u32 = 24_000;

/// App languages Kokoro speaks well enough to offer.
pub const LANGUAGES: [&str; 5] = ["en", "hi", "es", "fr", "zh"];

/// Opens one of the compressed dictionaries built into the crate.
fn inflate(packed: &[u8]) -> String {
    let mut text = String::new();
    std::io::Read::read_to_string(&mut flate2::read::GzDecoder::new(packed), &mut text)
        .expect("a built-in dictionary is damaged");
    text
}
