//! Speaks lines from standard input: `say <folder with the model> <voice> <language> <out folder>`.

use alexandria_voice::{KokoroModel, Voice, SAMPLE_RATE};
use std::io::{BufRead, Write};
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let mut next = || args.next().ok_or("say <model> <voice> <language> <out>");
    let (model, voice, language, out) = (
        PathBuf::from(next()?),
        next()?,
        next()?,
        PathBuf::from(next()?),
    );
    let started = std::time::Instant::now();
    let kokoro = KokoroModel::open(
        &model.join("config.json"),
        &model.join("kokoro-v1_0.safetensors"),
    )?;
    let voice = Voice::open(&model.join(format!("{voice}.bin")))?;
    eprintln!("opened in {:.1?}", started.elapsed());
    for (i, line) in std::io::stdin().lock().lines().enumerate() {
        let started = std::time::Instant::now();
        let samples = kokoro.speak(&line?, &language, &voice)?;
        eprintln!(
            "{i}: {:.1} s of sound in {:.1?}",
            samples.len() as f32 / SAMPLE_RATE as f32,
            started.elapsed()
        );
        let bytes = samples.len() as u32 * 2;
        let mut wav = std::fs::File::create(out.join(format!("{i}.wav")))?;
        wav.write_all(b"RIFF")?;
        wav.write_all(&(36 + bytes).to_le_bytes())?;
        wav.write_all(b"WAVEfmt \x10\0\0\0\x01\0\x01\0")?;
        wav.write_all(&SAMPLE_RATE.to_le_bytes())?;
        wav.write_all(&(SAMPLE_RATE * 2).to_le_bytes())?;
        wav.write_all(b"\x02\0\x10\0data")?;
        wav.write_all(&bytes.to_le_bytes())?;
        let pcm: Vec<u8> = samples
            .iter()
            .flat_map(|s| ((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes())
            .collect();
        wav.write_all(&pcm)?;
    }
    Ok(())
}
