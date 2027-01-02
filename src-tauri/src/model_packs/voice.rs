//! Studio's voices: the Kokoro model, its speakers, and speaking a sentence.
//!
//! The pack is device-wide and holds nothing about the instructor. It is
//! offered on computers only, where speaking keeps ahead of listening.
use super::registry::ModelFile;
use super::PackStore;
use serde::Serialize;
use std::path::Path;

/// Names the model in a sentence's key, so a new one never reuses old sound.
pub const MODEL: &str = "kokoro-82m-v1.0";
/// How the voice is credited.
pub const MODEL_NAME: &str = "Kokoro 82M";
pub const PROGRESS_EVENT: &str = "studio-voice-progress";
/// Longest sentence spoken at once.
pub const MAX_TEXT: usize = 1_200;

const WEIGHTS: &str = "kokoro-v1_0.safetensors";

// The safetensors copy holds the same bytes, tensor for tensor, as the
// checkpoint hexgrad published. It needs no pickle to read.
const MODEL_FILES: [ModelFile; 2] = [
    ModelFile {
        name: "config.json",
        url: "https://huggingface.co/hexgrad/Kokoro-82M/resolve/f3ff3571791e39611d31c381e3a41a3af07b4987/config.json",
        size: 2_351,
        sha256: "5abb01e2403b072bf03d04fde160443e209d7a0dad49a423be15196b9b43c17f",
    },
    ModelFile {
        name: WEIGHTS,
        url: "https://huggingface.co/mlx-community/Kokoro-82M-bf16/resolve/a71e4d38b236d968966a2002c4c895dbd12b1c3c/kokoro-v1_0.safetensors",
        size: 327_115_152,
        sha256: "4e9ecdf03b8b6cf906070390237feda473dc13327cb8d56a43deaa374c02acd8",
    },
];

/// A speaker an instructor can choose.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Speaker {
    pub id: &'static str,
    pub name: &'static str,
    pub language: &'static str,
    /// The accent, where a language has more than one.
    pub region: &'static str,
    #[serde(skip)]
    file: ModelFile,
}

macro_rules! speaker {
    ($id:literal, $name:literal, $language:literal, $region:literal, $sha256:literal) => {
        Speaker {
            id: $id,
            name: $name,
            language: $language,
            region: $region,
            file: ModelFile {
                name: concat!($id, ".bin"),
                url: concat!(
                    "https://huggingface.co/onnx-community/Kokoro-82M-v1.0-ONNX/resolve/1939ad2a8e416c0acfeecc08a694d14ef25f2231/voices/",
                    $id,
                    ".bin"
                ),
                size: 522_240,
                sha256: $sha256,
            },
        }
    };
}

/// The first speaker of a language is its default.
#[rustfmt::skip]
pub const SPEAKERS: [Speaker; 11] = [
    speaker!("af_heart", "Heart", "en", "US", "d583ccff3cdca2f7fae535cb998ac07e9fcb90f09737b9a41fa2734ec44a8f0b"),
    speaker!("am_michael", "Michael", "en", "US", "1d1f21dd8da39c30705cd4c75d039d265e9bc4a2a93ed09bc9e1b1225eb95ba1"),
    speaker!("bf_emma", "Emma", "en", "GB", "669fe0647f9dd04fcab92f1439a40eeb4c8b4ab1f82e4996fe3d918ce4a63b73"),
    speaker!("bm_george", "George", "en", "GB", "c4b235a4c1f2cd3b939fed08b899ce9385638b763f7b73a59616c4fc9bd6c9bc"),
    speaker!("hf_alpha", "Alpha", "hi", "", "040be6a4425411cc01fda5fd06693c76bfa78572632852bc8cda9c99232ffb56"),
    speaker!("hm_omega", "Omega", "hi", "", "b02d9222d9ed00ce26b302173a862c2c93f96cc40b5c422b8d14910b9ff34137"),
    speaker!("ef_dora", "Dora", "es", "", "f66ec66bd295acb18372e37008533a9a3228483ccd294e7538d5d9294ac9a532"),
    speaker!("em_alex", "Alex", "es", "", "27809e9eafdcbcfff90a3016c697568676531de2a2c39cee29c96c7bd6b83e95"),
    speaker!("ff_siwis", "Siwis", "fr", "", "a35f5675ad08948e326ae75fd0ea16ba5d0042e4f76b5f3d1df77d0a48c54861"),
    speaker!("zf_xiaobei", "Xiaobei", "zh", "", "5dde6e1c9c4f12c8b327bc29c0cee361a23b52b952c04636858ba637ec66e640"),
    speaker!("zm_yunxi", "Yunxi", "zh", "", "7243892fb4e560d47014090ddf010f8b8b790f3c6b029ff82b2ac06aa4e27c8b"),
];

pub fn speaker(id: &str) -> Option<&'static Speaker> {
    SPEAKERS.iter().find(|speaker| speaker.id == id)
}

/// Identifies what a sentence sounds like.
pub fn key(speaker: &Speaker, text: &str) -> String {
    blake3::hash(format!("{MODEL}\0{}\0{text}", speaker.id).as_bytes())
        .to_hex()
        .to_string()
}

pub struct VoicePack {
    pub files: PackStore,
    #[cfg(desktop)]
    engine: engine::Engine,
}

impl VoicePack {
    pub fn new(root: &Path) -> Self {
        let speakers = SPEAKERS.iter().map(|speaker| speaker.file);
        Self {
            files: PackStore::new(
                root,
                MODEL,
                MODEL,
                MODEL_FILES.into_iter().chain(speakers).collect(),
                include_bytes!("../../../crates/alexandria-voice/LICENSE-APACHE"),
            ),
            #[cfg(desktop)]
            engine: Default::default(),
        }
    }

    pub async fn remove(&self) -> std::io::Result<()> {
        #[cfg(desktop)]
        self.engine.close();
        self.files.remove().await
    }

    /// Says one sentence, as a mono WAV file. Takes seconds of computing, so
    /// it runs off the async threads. Sentences wait for one another.
    #[cfg(desktop)]
    pub fn speak(&self, speaker: &Speaker, text: &str) -> Result<Vec<u8>, String> {
        let samples = self.engine.speak(self.files.path(), speaker, text)?;
        Ok(wav(&samples, alexandria_voice::SAMPLE_RATE))
    }

    /// Lets the model go once nobody has used it for a while.
    #[cfg(desktop)]
    pub fn close_if_idle(&self) {
        self.engine.close_if_idle();
    }
}

#[cfg(desktop)]
fn wav(samples: &[f32], rate: u32) -> Vec<u8> {
    let bytes = samples.len() as u32 * 2;
    let mut out = Vec::with_capacity(44 + bytes as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + bytes).to_le_bytes());
    // A 16-byte format block: PCM, one channel.
    out.extend_from_slice(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 2).to_le_bytes());
    out.extend_from_slice(b"\x02\0\x10\0data");
    out.extend_from_slice(&bytes.to_le_bytes());
    for sample in samples {
        let level = (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16;
        out.extend_from_slice(&level.to_le_bytes());
    }
    out
}

#[cfg(desktop)]
mod engine {
    use super::{Speaker, WEIGHTS};
    use alexandria_voice::{KokoroModel, Voice};
    use std::path::Path;
    use std::sync::{Mutex, MutexGuard};
    use std::time::{Duration, Instant};

    /// The open model takes about 330 MB.
    pub const IDLE: Duration = Duration::from_secs(120);

    struct Open {
        model: KokoroModel,
        used: Instant,
    }

    #[derive(Default)]
    pub struct Engine(Mutex<Option<Open>>);

    impl Engine {
        fn open(&self) -> MutexGuard<'_, Option<Open>> {
            self.0.lock().unwrap_or_else(|p| p.into_inner())
        }

        pub fn speak(
            &self,
            files: &Path,
            speaker: &Speaker,
            text: &str,
        ) -> Result<Vec<f32>, String> {
            let mut open = self.open();
            let model = match open.take() {
                Some(open) => open.model,
                None => KokoroModel::open(&files.join("config.json"), &files.join(WEIGHTS))
                    .map_err(|e| e.to_string())?,
            };
            let spoken = Voice::open(&files.join(speaker.file.name)).and_then(|voice| {
                let language = match speaker.region {
                    "GB" => "en-gb",
                    _ => speaker.language,
                };
                model.speak(text, language, &voice)
            });
            *open = Some(Open {
                model,
                used: Instant::now(),
            });
            spoken.map_err(|e| e.to_string())
        }

        pub fn close(&self) {
            *self.open() = None;
        }

        pub fn close_if_idle(&self) {
            let mut open = self.open();
            if open.as_ref().is_some_and(|o| o.used.elapsed() >= IDLE) {
                *open = None;
            }
        }
    }
}

#[cfg(desktop)]
pub use engine::IDLE;

#[cfg(all(test, desktop))]
mod tests {
    use super::*;

    #[test]
    fn every_language_the_engine_speaks_has_a_speaker_and_no_other() {
        let offered: std::collections::BTreeSet<_> =
            SPEAKERS.iter().map(|speaker| speaker.language).collect();
        assert_eq!(offered, alexandria_voice::LANGUAGES.into_iter().collect());
    }

    #[test]
    fn a_sentence_is_kept_apart_by_speaker_and_words() {
        let (heart, emma) = (
            speaker("af_heart").expect("heart"),
            speaker("bf_emma").expect("emma"),
        );
        assert_eq!(key(heart, "Hello."), key(heart, "Hello."));
        assert_ne!(key(heart, "Hello."), key(emma, "Hello."));
        assert_ne!(key(heart, "Hello."), key(heart, "Hello!"));
        assert!(speaker("../config").is_none());
    }

    #[test]
    fn a_wav_says_how_long_it_is() {
        let file = wav(&[0.0, 1.0, -2.0], 24_000);
        assert_eq!(file.len(), 50);
        assert_eq!(&file[40..44], 6_u32.to_le_bytes());
        assert_eq!(&file[46..48], i16::MAX.to_le_bytes());
        assert_eq!(&file[48..50], (-i16::MAX).to_le_bytes());
    }

    #[tokio::test]
    #[ignore = "downloads the 333 MB voice pack"]
    async fn the_pinned_files_download_and_verify() {
        let folder = tempfile::tempdir().expect("folder");
        let pack = VoicePack::new(folder.path());
        let client = crate::model_packs::download::download_client().expect("client");
        let outcome = pack
            .files
            .install(&client, true, || None, &mut |_| {})
            .await
            .expect("downloads");
        assert_eq!(outcome, crate::model_packs::InstallOutcome::Installed);
        assert!(pack.files.installed());
    }

    /// `STUDIO_VOICE_MODEL=<folder>` speaks with the real model.
    #[test]
    #[ignore = "needs the 333 MB voice pack"]
    fn the_real_model_says_a_sentence_in_the_time_it_should_take() {
        let folder = std::env::var("STUDIO_VOICE_MODEL").expect("STUDIO_VOICE_MODEL");
        let engine = engine::Engine::default();
        let speaker = speaker("af_heart").expect("heart");
        let samples = engine
            .speak(
                Path::new(&folder),
                speaker,
                "January had forty new customers, and eighteen of them bought again in February.",
            )
            .expect("speaks");
        let seconds = samples.len() as f32 / alexandria_voice::SAMPLE_RATE as f32;
        assert!((5.0..5.6).contains(&seconds), "took {seconds} s");
    }
}
