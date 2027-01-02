//! Kokoro-82M: text in, 24 kHz samples out.
//!
//! Derived from any-tts 0.2.0. The loader and the public interface are
//! Alexandria's; [`KokoroModel::forward_with_tokens`] and the phoneme chunking
//! are upstream's.

use std::collections::HashMap;
use std::path::Path;

use candle_core::{DType, Device, IndexOp, Module, Tensor};
use candle_nn::VarBuilder;

use crate::error::{TtsError, TtsResult};

use super::albert::Albert;
use super::config::KokoroConfig;
use super::decoder::IstftDecoder;
use super::phonemizer;
use super::prosody::ProsodyPredictor;
use super::text_encoder::TextEncoder;

/// Width of each half of a voice: the decoder's style, then the predictor's.
const STYLE_DIM: usize = 128;
/// A voice file is this many styles of `2 * STYLE_DIM` little-endian floats,
/// one for each length of phrase.
const VOICE_ROWS: usize = 510;

#[derive(Debug)]
struct PhonemeChunk {
    ids: Vec<u32>,
    pause_after_ms: u32,
}

/// Split only when necessary, retaining every valid phoneme token. Prefer
/// sentence ends, then clause ends, then word boundaries, with a hard split
/// reserved for a single word longer than the context window.
fn chunk_phonemes(
    phonemes: &str,
    vocab: &HashMap<String, u32>,
    max_tokens: usize,
) -> TtsResult<Vec<PhonemeChunk>> {
    if max_tokens == 0 {
        return Err(TtsError::ConfigError(
            "Kokoro context window is empty".into(),
        ));
    }
    let mut tokens: Vec<(u32, u8)> = Vec::new();
    let mut previous_boundary = 0;
    for ch in phonemes.chars() {
        let boundary = match ch {
            '.' | '!' | '?' | '。' | '！' | '？' | '\n' => 3,
            ',' | ';' | ':' | '，' | '；' | '：' => 2,
            ch if ch.is_whitespace() => previous_boundary.max(1),
            _ => 0,
        };
        let mut utf8 = [0u8; 4];
        if let Some(&id) = vocab.get(ch.encode_utf8(&mut utf8) as &str) {
            tokens.push((id, boundary));
        } else if boundary > 0 {
            if let Some((_, previous)) = tokens.last_mut() {
                *previous = (*previous).max(boundary);
            }
        }
        previous_boundary = boundary;
    }
    if tokens.is_empty() {
        return Err(TtsError::TokenizerError(
            "No valid phoneme tokens found in input".into(),
        ));
    }
    let mut chunks = Vec::new();
    let mut start = 0;
    while start < tokens.len() {
        let limit = start.saturating_add(max_tokens).min(tokens.len());
        let (end, boundary) = if limit == tokens.len() {
            (limit, 0)
        } else {
            let preferred = (1..=3).rev().find_map(|rank| {
                tokens[start..limit]
                    .iter()
                    .rposition(|(_, boundary)| *boundary == rank)
                    .map(|offset| (start + offset + 1, rank))
            });
            preferred.unwrap_or((limit, 0))
        };
        chunks.push(PhonemeChunk {
            ids: tokens[start..end].iter().map(|(id, _)| *id).collect(),
            pause_after_ms: match boundary {
                3 => 200,
                2 => 100,
                _ => 0,
            },
        });
        start = end;
    }
    Ok(chunks)
}

/// Top up an existing quiet tail instead of adding another full pause after
/// punctuation that the duration predictor has already rendered as silence.
fn ensure_boundary_pause(samples: &mut Vec<f32>, sample_rate: u32, millis: u32, speed: f64) {
    let target = (sample_rate as f64 * millis as f64 / (1000.0 * speed)).round() as usize;
    let existing = samples
        .iter()
        .rev()
        .take(target)
        .take_while(|sample| sample.abs() < 0.003)
        .count();
    samples.resize(samples.len() + target.saturating_sub(existing), 0.0);
}

pub struct KokoroModel {
    config: KokoroConfig,
    bert: Albert,
    bert_encoder: candle_nn::Linear,
    predictor: ProsodyPredictor,
    text_encoder: TextEncoder,
    decoder: IstftDecoder,
    device: Device,
}

/// One speaker, read from a voice file.
pub struct Voice(Tensor);

impl Voice {
    pub fn open(path: &Path) -> TtsResult<Self> {
        let bytes = std::fs::read(path)?;
        if bytes.len() != VOICE_ROWS * 2 * STYLE_DIM * 4 {
            return Err(TtsError::UnknownVoice(format!(
                "{} is not a voice file",
                path.display()
            )));
        }
        let shape = [VOICE_ROWS, 2 * STYLE_DIM];
        Ok(Self(Tensor::from_raw_buffer(
            &bytes,
            DType::F32,
            &shape,
            &Device::Cpu,
        )?))
    }

    fn style(&self, tokens: usize) -> TtsResult<Tensor> {
        let row = tokens.saturating_sub(3).min(VOICE_ROWS - 1);
        Ok(self.0.i(row)?.unsqueeze(0)?)
    }
}

impl KokoroModel {
    /// Opens `config.json` and the checkpoint in safetensors form.
    pub fn open(config: &Path, weights: &Path) -> TtsResult<Self> {
        let config = KokoroConfig::from_bytes(std::fs::read(config)?)?;
        let device = Device::Cpu;
        let tensors = candle_core::safetensors::load(weights, &device)?;
        let vb = VarBuilder::from_tensors(tensors, DType::F32, &device);
        let istft = &config.istftnet;
        Ok(Self {
            bert: Albert::load(&config.plbert, vb.pp("bert"), &device)?,
            bert_encoder: candle_nn::linear(
                config.plbert.hidden_size,
                config.hidden_dim,
                vb.pp("bert_encoder"),
            )?,
            predictor: ProsodyPredictor::load(
                config.style_dim,
                config.hidden_dim,
                config.n_layer,
                config.max_dur,
                vb.pp("predictor"),
                &device,
            )?,
            text_encoder: TextEncoder::load(
                config.hidden_dim,
                config.text_encoder_kernel_size,
                config.n_layer,
                config.n_token,
                vb.pp("text_encoder"),
                &device,
            )?,
            decoder: IstftDecoder::load(
                config.hidden_dim,
                config.style_dim,
                config.n_mels,
                &istft.resblock_kernel_sizes,
                &istft.upsample_rates,
                istft.upsample_initial_channel,
                &istft.resblock_dilation_sizes,
                &istft.upsample_kernel_sizes,
                istft.gen_istft_n_fft,
                istft.gen_istft_hop_size,
                vb.pp("decoder"),
                &device,
                DType::F32,
            )?,
            device,
            config,
        })
    }

    /// Speaks `text`, which should be a sentence or two.
    pub fn speak(&self, text: &str, language: &str, voice: &Voice) -> TtsResult<Vec<f32>> {
        let phonemes = phonemizer::phonemize(text, language, &self.config.vocab)?;
        let room = self.config.plbert.max_position_embeddings.saturating_sub(2);
        let mut samples = Vec::new();
        for chunk in chunk_phonemes(&phonemes, &self.config.vocab, room)? {
            let ids: Vec<u32> = std::iter::once(0)
                .chain(chunk.ids)
                .chain(std::iter::once(0))
                .collect();
            let audio = self.forward_with_tokens(&ids, &voice.style(ids.len())?, 1.0)?;
            samples.extend(audio.flatten_all()?.to_vec1::<f32>()?);
            ensure_boundary_pause(&mut samples, crate::SAMPLE_RATE, chunk.pause_after_ms, 1.0);
        }
        Ok(samples)
    }

    /// Full forward pass with pre-tokenized input.
    ///
    /// `input_ids`: padded phoneme token IDs [0, ...ids..., 0]
    /// `ref_s`: [1, 256] voice embedding
    /// `speed`: speaking speed factor (1.0 = normal)
    ///
    /// Returns: [1, num_samples] audio waveform
    fn forward_with_tokens(
        &self,
        input_ids: &[u32],
        ref_s: &Tensor,
        speed: f64,
    ) -> TtsResult<Tensor> {
        let seq_len = input_ids.len();

        // Create input tensor: [1, seq_len]
        let ids_tensor = Tensor::new(input_ids, &self.device)?.unsqueeze(0)?;

        // Create input lengths tensor
        let input_lengths = Tensor::new(&[seq_len as u32], &self.device)?;

        // Create text mask: True for positions beyond the actual length
        // For single-sequence inference, all positions are valid → mask is all False
        let text_mask = Tensor::zeros((1, seq_len), DType::U8, &self.device)?;

        // Step 1: ALBERT (PL-BERT) encoding
        let bert_out = self.bert.forward_unmasked(&ids_tensor)?;
        // [1, seq_len, plbert_hidden_size]

        // Step 2: Project to hidden dim and transpose
        let d_en = self.bert_encoder.forward(&bert_out)?;
        // [1, seq_len, hidden_dim]
        let d_en = d_en.transpose(1, 2)?;
        // [1, hidden_dim, seq_len]

        // Step 3: Split style vector
        // ref_s[:, 128:] → predictor style
        // ref_s[:, :128] → decoder style
        let s_pred = ref_s.narrow(1, STYLE_DIM, STYLE_DIM)?;
        let s_dec = ref_s.narrow(1, 0, STYLE_DIM)?;

        // Step 4: Prosody prediction — duration
        let d = self
            .predictor
            .text_encoder
            .forward(&d_en, &s_pred, &input_lengths, &text_mask)?;
        // d: [1, seq_len, hidden_dim]

        let duration = self.predictor.predict_duration(&d, &s_pred)?;
        // [1, seq_len]

        // Apply speed
        let duration = duration.broadcast_mul(
            &Tensor::new((1.0 / speed) as f32, duration.device())?.to_dtype(duration.dtype())?,
        )?;

        // Round and clamp durations
        let pred_dur = Self::round_and_clamp_durations(&duration)?;
        // Vec<usize>

        // Step 5: Duration alignment
        if pred_dur.iter().all(|duration| *duration == 0) {
            return Err(TtsError::ModelError(
                "All predicted durations are zero".into(),
            ));
        }

        let alignment_indices = Self::build_alignment_indices(&pred_dur, &self.device)?;

        // Expand features by gathering the token for each duration frame.
        let en = Self::expand_by_alignment(&d.transpose(1, 2)?, &alignment_indices)?;

        // Step 7: Predict F0 and noise
        let (f0_pred, n_pred) = self.predictor.f0_n_predict(&en, &s_pred)?;
        // f0_pred: [1, aligned_len * 2]
        // n_pred: [1, aligned_len * 2]

        // Step 8: Text encoder
        let t_en = self
            .text_encoder
            .forward(&ids_tensor, &input_lengths, &text_mask)?;
        // [1, hidden_dim, seq_len]

        // Step 9: Align text encoder output
        let asr = Self::expand_by_alignment(&t_en, &alignment_indices)?;
        // [1, hidden_dim, aligned_len]

        // Step 10: Decode to audio
        let audio = self.decoder.forward(&asr, &f0_pred, &n_pred, &s_dec)?;
        // [1, num_samples]

        Ok(audio)
    }

    /// Round durations to integers and clamp to minimum of 1.
    fn round_and_clamp_durations(duration: &Tensor) -> TtsResult<Vec<usize>> {
        const DURATION_ROUND_EPSILON: f32 = 2.5e-4;

        let dur_f32: Vec<f32> = duration
            .squeeze(0)?
            .to_dtype(DType::F32)?
            .to_vec1()
            .map_err(TtsError::ComputeError)?;

        if dur_f32.iter().any(|d| !d.is_finite()) {
            return Err(TtsError::ModelError(
                "Kokoro predicted a non-finite duration".into(),
            ));
        }
        Ok(dur_f32
            .iter()
            .map(|&d| (d + DURATION_ROUND_EPSILON).round().max(1.0) as usize)
            .collect())
    }

    /// Token index for every output duration frame; avoids a dense one-hot matrix.
    fn build_alignment_indices(pred_dur: &[usize], device: &Device) -> TtsResult<Tensor> {
        let aligned_len = pred_dur
            .iter()
            .try_fold(0usize, |sum, &duration| sum.checked_add(duration))
            .ok_or_else(|| TtsError::ModelError("Duration alignment length overflow".into()))?;
        let mut indices = Vec::new();
        indices.try_reserve_exact(aligned_len).map_err(|e| {
            TtsError::ModelError(format!("Cannot allocate duration alignment: {e}"))
        })?;
        for (index, &duration) in pred_dur.iter().enumerate() {
            let index = u32::try_from(index)
                .map_err(|_| TtsError::ModelError("Too many duration tokens".into()))?;
            indices.extend(std::iter::repeat_n(index, duration));
        }
        Tensor::from_vec(indices, aligned_len, device).map_err(TtsError::from)
    }

    fn expand_by_alignment(features: &Tensor, indices: &Tensor) -> TtsResult<Tensor> {
        features
            .contiguous()?
            .index_select(indices, 2)
            .map_err(TtsError::from)
    }
}
