//! The audio of dictations in the history, in `%LOCALAPPDATA%\Quill\Recordings`,
//! one `<entry id>.wav` each (16 kHz mono PCM16). A recording never outlives
//! its history entry.

use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};

use quill_core::speech::SAMPLE_RATE;
use uuid::Uuid;

use crate::stores::Stores;

const HEADER: usize = 44;
/// The most a quiet recording is raised for playback (40 dB).
const MAX_GAIN: f32 = 100.0;

fn file(dir: &Path, id: Uuid) -> PathBuf {
    dir.join(format!("{id}.wav"))
}

fn wav(samples: &[f32]) -> Vec<u8> {
    let (rate, size) = (SAMPLE_RATE as u32, samples.len() as u32 * 2);
    let mut out = Vec::with_capacity(HEADER + samples.len() * 2);
    out.extend(b"RIFF");
    out.extend((36 + size).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(rate.to_le_bytes());
    out.extend((rate * 2).to_le_bytes());
    out.extend(2u16.to_le_bytes());
    out.extend(16u16.to_le_bytes());
    out.extend(b"data");
    out.extend(size.to_le_bytes());
    out.extend(samples.iter().flat_map(|s| ((s * 32768.0).round() as i16).to_le_bytes()));
    out
}

/// Raise a quiet recording to a comfortable volume. The loudest 0.1% is
/// ignored, so one key press doesn't hold the voice down.
fn louder(wav: &mut [u8]) {
    let Some(data) = wav.get_mut(HEADER..) else { return };
    let mut levels: Vec<u16> = data.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]).unsigned_abs()).collect();
    if levels.is_empty() {
        return;
    }
    let at = (levels.len() - 1) * 999 / 1000;
    let peak = (*levels.select_nth_unstable(at).1).max(1);
    let gain = (0.7 * 32768.0 / peak as f32).clamp(1.0, MAX_GAIN);
    for b in data.chunks_exact_mut(2) {
        let raised = (i16::from_le_bytes([b[0], b[1]]) as f32 * gain) as i16;
        b.copy_from_slice(&raised.to_le_bytes());
    }
}

fn save_in(dir: &Path, id: Uuid, samples: &[f32]) -> io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let part = dir.join(format!("{id}.part"));
    std::fs::write(&part, wav(samples))?;
    std::fs::rename(part, file(dir, id))
}

/// Delete the recordings `keep` leaves out. The folder is listed before
/// `keep` runs: a recording is written after its entry is added, so one
/// saved meanwhile is never taken for a leftover.
fn sweep_in(dir: &Path, keep: impl FnOnce() -> HashSet<Uuid>) {
    let Ok(files) = std::fs::read_dir(dir) else { return };
    let ours: Vec<(Uuid, PathBuf)> = files
        .flatten()
        .map(|f| f.path())
        .filter(|p| p.extension().is_some_and(|x| x == "wav" || x == "part"))
        .filter_map(|p| Some((Uuid::parse_str(p.file_stem()?.to_str()?).ok()?, p)))
        .collect();
    if ours.is_empty() {
        return;
    }
    let keep = keep();
    for (_, path) in ours.iter().filter(|(id, _)| !keep.contains(id)) {
        if let Err(e) = std::fs::remove_file(path) {
            log::warn!("could not delete a recording: {e}");
        }
    }
}

/// Keep the audio of the history entry `id`, which must already be added.
pub fn save(stores: &Stores, id: Uuid, samples: &[f32]) {
    if let Err(e) = save_in(&crate::paths::recordings_dir(), id, samples) {
        log::warn!("could not save a recording: {e}");
    }
    // Recordings were turned off, or the history cleared, while it was written.
    if stores.settings.read(|s| s.voice_dictation.keeps_recordings()) {
        sweep(stores);
    } else {
        clear();
    }
}

/// Delete recordings whose history entry is gone.
pub fn sweep(stores: &Stores) {
    sweep_in(&crate::paths::recordings_dir(), || stores.history.read(|h| h.entries.iter().map(|e| e.id).collect()));
}

pub fn clear() {
    sweep_in(&crate::paths::recordings_dir(), HashSet::new);
}

pub fn exists(id: Uuid) -> bool {
    file(&crate::paths::recordings_dir(), id).is_file()
}

/// A recording as a WAV file, loud enough to listen to.
pub fn for_playback(id: Uuid) -> io::Result<Vec<u8>> {
    let mut wav = std::fs::read(file(&crate::paths::recordings_dir(), id))?;
    louder(&mut wav);
    Ok(wav)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("quill-recordings-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_saved_recording_reads_back_as_it_was_heard() {
        let dir = temp();
        let id = Uuid::new_v4();
        // Quiet, like a microphone with little gain; and past full scale.
        let mut samples: Vec<f32> = (0..16_000).map(|i| (i as f32 * 0.05).sin() * 0.004).collect();
        samples.extend([1.5, -1.5]);
        save_in(&dir, id, &samples).unwrap();
        let back = crate::bench::read_wav(&file(&dir, id)).unwrap();
        assert_eq!(back.len(), samples.len());
        for (a, b) in samples.iter().zip(&back) {
            assert!((a.clamp(-1.0, 1.0) - b).abs() <= 1.0 / 32768.0, "{a} {b}");
        }
        assert!(!dir.join(format!("{id}.part")).exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn sweeping_keeps_what_history_has_and_files_that_are_not_ours() {
        let dir = temp();
        let (kept, gone, unfinished) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        save_in(&dir, kept, &[0.1]).unwrap();
        save_in(&dir, gone, &[0.1]).unwrap();
        std::fs::write(dir.join(format!("{unfinished}.part")), "x").unwrap();
        std::fs::write(dir.join("my notes.wav"), "x").unwrap();
        let late = Uuid::new_v4();
        sweep_in(&dir, || {
            save_in(&dir, late, &[0.1]).unwrap();
            HashSet::from([kept])
        });
        let left = |id| file(&dir, id).exists();
        assert!(left(kept) && left(late) && !left(gone));
        assert!(!dir.join(format!("{unfinished}.part")).exists());
        assert!(dir.join("my notes.wav").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn playback_raises_a_quiet_voice_and_leaves_a_loud_one() {
        let voice = |level: f32| -> Vec<f32> { (0..16_000).map(|i| (i as f32 * 0.05).sin() * level).collect() };
        let loudest = |wav: &[u8]| wav[HEADER..].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]).unsigned_abs()).max().unwrap();
        let mut quiet = wav(&voice(0.02));
        louder(&mut quiet);
        assert!((22_000..24_000).contains(&loudest(&quiet)), "{}", loudest(&quiet));
        // One key press louder than the voice.
        let mut clicked = voice(0.02);
        clicked[500] = 0.9;
        let mut clicked = wav(&clicked);
        louder(&mut clicked);
        assert_eq!(loudest(&clicked), 32_767);
        let second = |w: &[u8]| { let mut v: Vec<u16> = w[HEADER..].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]).unsigned_abs()).collect(); v.sort(); v[v.len() - 2] };
        assert!(second(&clicked) > 20_000);
        let loud = wav(&voice(0.9));
        let mut same = loud.clone();
        louder(&mut same);
        assert_eq!(same, loud);
        let mut silent = wav(&[0.0; 100]);
        louder(&mut silent);
        assert!(silent[HEADER..].iter().all(|b| *b == 0));
        louder(&mut wav(&[]));
    }
}
