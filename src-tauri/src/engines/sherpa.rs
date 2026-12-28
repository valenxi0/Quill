//! Parakeet TDT 0.6B v3 and Cohere Transcribe through sherpa-onnx (ONNX
//! Runtime, CPU).

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;

use quill_core::engines::{ascii_path, bpe_vocab_from_tokens, single_char_pieces, spellable};
use quill_core::segments::{pad, split};
use quill_core::stitch::{self, swap_names, words, Word};
use quill_core::text::finish::{join_seams, strip_special_tokens};
use quill_core::text::vocabulary::{hotword_terms, MAX_HOTWORDS};
use sherpa_onnx::{OfflineCohereTranscribeModelConfig, OfflineRecognizer, OfflineRecognizerConfig, OfflineTransducerModelConfig};

use super::{Hotwords, SpeechEngine, TranscribeRequest, Transcript};

fn file(dir: &Path, name: &str) -> Result<Option<String>, String> {
    let p = dir.join(name);
    if !p.exists() {
        return Err(format!("{} is missing. Download the engine again.", p.display()));
    }
    Ok(Some(p.to_string_lossy().into_owned()))
}

fn decode(rec: &OfflineRecognizer, samples: &[f32], language: Option<&str>) -> Result<String, String> {
    decode_with(rec, samples, language, &[]).map(|(text, _)| text)
}

fn decode_with(rec: &OfflineRecognizer, samples: &[f32], language: Option<&str>, hotwords: &[String]) -> Result<(String, Vec<Word>), String> {
    let stream = if hotwords.is_empty() { rec.create_stream() } else { rec.create_stream_with_hotwords(&hotwords.join("/")) };
    if let Some(lang) = language {
        stream.set_option("language", lang);
    }
    stream.accept_waveform(16_000, samples);
    rec.decode(&stream);
    let result = stream.get_result().ok_or("The recognizer returned no result.")?;
    let words = words(&result.text, &result.tokens, result.timestamps.as_deref().unwrap_or_default());
    Ok((result.text.trim().to_string(), words))
}

pub(crate) const HOTWORDS_SCORE: f32 = 1.5;
const MIN_SECONDS: f32 = 1.0;
/// Cohere's decoder cache runs out mid-word past ~25 s.
const COHERE_MAX_SECONDS: f32 = 20.0;

#[cfg(windows)]
fn short_path(p: &Path) -> Option<String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::GetShortPathNameW;
    let wide: Vec<u16> = p.as_os_str().encode_wide().chain([0]).collect();
    let needed = unsafe { GetShortPathNameW(PCWSTR(wide.as_ptr()), None) };
    if needed == 0 {
        return None;
    }
    let mut buf = vec![0u16; needed as usize];
    let len = unsafe { GetShortPathNameW(PCWSTR(wide.as_ptr()), Some(&mut buf)) } as usize;
    (len > 0 && len < buf.len()).then(|| String::from_utf16(&buf[..len]).ok()).flatten()
}

#[cfg(not(windows))]
fn short_path(_: &Path) -> Option<String> {
    None
}

pub(crate) fn hotword_vocab(dir: &Path) -> Option<(String, HashSet<char>)> {
    let tokens = std::fs::read_to_string(dir.join("tokens.txt")).ok()?;
    let path = dir.join("bpe.vocab");
    if let Err(e) = std::fs::write(&path, bpe_vocab_from_tokens(&tokens)) {
        log::warn!("parakeet hotwords off: {e}");
        return None;
    }
    let Some(usable) = ascii_path(&path.to_string_lossy(), short_path(&path).as_deref()) else {
        log::warn!("parakeet hotwords off: no ASCII path to {}", path.display());
        return None;
    };
    Some((usable, single_char_pieces(&tokens)))
}

pub(crate) fn parakeet_config(dir: &Path, threads: usize, hotword_vocab: Option<String>) -> Result<OfflineRecognizerConfig, String> {
    let mut c = OfflineRecognizerConfig::default();
    c.model_config.transducer = OfflineTransducerModelConfig {
        encoder: file(dir, "encoder.int8.onnx")?,
        decoder: file(dir, "decoder.int8.onnx")?,
        joiner: file(dir, "joiner.int8.onnx")?,
    };
    c.model_config.tokens = file(dir, "tokens.txt")?;
    c.model_config.model_type = Some("nemo_transducer".into());
    c.model_config.num_threads = threads as i32;
    c.model_config.provider = Some("cpu".into());
    c.decoding_method = Some("greedy_search".into());
    if let Some(vocab) = hotword_vocab {
        c.decoding_method = Some("modified_beam_search".into());
        c.model_config.modeling_unit = Some("bpe".into());
        c.model_config.bpe_vocab = Some(vocab);
        c.hotwords_score = HOTWORDS_SCORE;
    }
    Ok(c)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Decoding {
    Greedy,
    Hotwords,
    Unavailable,
}

pub struct Parakeet {
    dir: PathBuf,
    threads: usize,
    rec: Option<OfflineRecognizer>,
    /// Hears the same audio again for the vocabulary. Beam search, which
    /// hotwords need, drops speech after a pause, so only names are taken
    /// from it.
    names: Option<OfflineRecognizer>,
    decoding: Decoding,
    hotwords: Hotwords,
    pieces: HashSet<char>,
}

impl Parakeet {
    pub fn new(dir: PathBuf, threads: usize, hotwords: Hotwords) -> Self {
        Self { dir, threads, rec: None, names: None, decoding: Decoding::Greedy, hotwords, pieces: HashSet::new() }
    }

    fn target(&self) -> Decoding {
        match (self.hotwords.on.load(Relaxed), self.decoding) {
            (_, Decoding::Unavailable) => Decoding::Unavailable,
            (false, _) => Decoding::Greedy,
            (true, _) => Decoding::Hotwords,
        }
    }

    fn create_hotwords(&mut self) -> Result<Option<OfflineRecognizer>, String> {
        let Some((vocab, pieces)) = hotword_vocab(&self.dir) else { return Ok(None) };
        let rec = OfflineRecognizer::create(&parakeet_config(&self.dir, self.threads, Some(vocab))?);
        if rec.is_none() {
            log::warn!("parakeet hotwords off: beam search did not start");
        }
        self.pieces = pieces;
        Ok(rec)
    }
}

impl SpeechEngine for Parakeet {
    fn load(&mut self) -> Result<(), String> {
        if self.is_loaded() {
            return Ok(());
        }
        let mut decoding = self.target();
        self.names = None;
        if decoding == Decoding::Hotwords {
            self.names = self.create_hotwords()?;
            if self.names.is_none() {
                decoding = Decoding::Unavailable;
            }
            self.hotwords.unavailable.store(self.names.is_none(), Relaxed);
        }
        if self.rec.is_none() {
            let rec = OfflineRecognizer::create(&parakeet_config(&self.dir, self.threads, None)?)
                .ok_or("Parakeet could not start. The model files may be damaged.")?;
            self.rec = Some(rec);
        }
        // Warm up so the first dictation doesn't pay for graph initialization.
        for rec in self.rec.iter().chain(&self.names) {
            let _ = decode(rec, &vec![0.0; 16_000], None);
        }
        self.decoding = decoding;
        Ok(())
    }

    fn is_loaded(&self) -> bool {
        self.rec.is_some() && self.decoding == self.target()
    }

    fn transcribe(&mut self, samples: &[f32], request: &TranscribeRequest) -> Result<Transcript, String> {
        let rec = self.rec.as_ref().ok_or("Parakeet is not loaded.")?;
        let samples = pad(samples, MIN_SECONDS);
        let hotwords = hotword_terms(&request.vocabulary_terms, |t| spellable(t, &self.pieces), MAX_HOTWORDS);
        let names = self.names.as_ref().filter(|_| !hotwords.is_empty());
        // Side by side, so the speaker hardly waits for the second hearing.
        let (heard, hinted) = std::thread::scope(|s| {
            let hinted = names.map(|names| s.spawn(|| decode_with(names, &samples, None, &hotwords)));
            (decode_with(rec, &samples, None, &[]), hinted.map(|h| h.join()))
        });
        let (mut text, mut words) = heard?;
        if words.is_empty() && !text.is_empty() {
            log::warn!("parakeet: no usable word times, so this piece is not joined");
        }
        match hinted {
            Some(Ok(Ok((_, hinted)))) if swap_names(&mut words, &hinted, &hotwords) => text = stitch::text(&words),
            Some(Err(_) | Ok(Err(_))) => log::warn!("parakeet: the second hearing for names failed"),
            _ => {}
        }
        Ok(Transcript { text, words, language: None })
    }

    fn unload(&mut self) {
        self.rec = None;
        self.names = None;
        self.decoding = Decoding::Greedy;
    }

    fn accelerator(&self) -> String {
        "CPU (ONNX Runtime)".into()
    }
}

pub struct Cohere {
    dir: PathBuf,
    threads: usize,
    rec: Option<OfflineRecognizer>,
}

impl Cohere {
    pub fn new(dir: PathBuf, threads: usize) -> Self {
        Self { dir, threads, rec: None }
    }
}

impl SpeechEngine for Cohere {
    fn load(&mut self) -> Result<(), String> {
        if self.rec.is_some() {
            return Ok(());
        }
        let mut c = OfflineRecognizerConfig::default();
        c.model_config.cohere_transcribe = OfflineCohereTranscribeModelConfig {
            encoder: file(&self.dir, "encoder.int8.onnx")?,
            decoder: file(&self.dir, "decoder.int8.onnx")?,
            language: Some("en".into()),
            use_punct: true,
            use_itn: true,
        };
        file(&self.dir, "encoder.int8.onnx.data")?;
        c.model_config.tokens = file(&self.dir, "tokens.txt")?;
        c.model_config.num_threads = self.threads as i32;
        c.model_config.provider = Some("cpu".into());
        let rec = OfflineRecognizer::create(&c).ok_or("Cohere Transcribe could not start. The model files may be damaged.")?;
        // Warm with 1 s of silence, twice.
        for _ in 0..2 {
            let _ = decode(&rec, &vec![0.0; 16_000], Some("en"));
        }
        self.rec = Some(rec);
        Ok(())
    }

    fn is_loaded(&self) -> bool {
        self.rec.is_some()
    }

    fn transcribe(&mut self, samples: &[f32], request: &TranscribeRequest) -> Result<Transcript, String> {
        let rec = self.rec.as_ref().ok_or("Cohere Transcribe is not loaded.")?;
        let lang = request.language.clone().unwrap_or_else(|| "en".into());
        let pieces = split(samples, COHERE_MAX_SECONDS)
            .into_iter()
            .map(|r| decode(rec, &pad(&samples[r], MIN_SECONDS), Some(&lang)).map(|t| strip_special_tokens(&t)))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Transcript { text: join_seams(&pieces), language: Some(lang), ..Default::default() })
    }

    fn unload(&mut self) {
        self.rec = None;
    }

    fn accelerator(&self) -> String {
        "CPU (ONNX Runtime)".into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decoding_follows_the_switch_but_unavailable_stays_put() {
        let hotwords = Hotwords::default();
        let mut p = Parakeet::new(PathBuf::from("missing"), 1, hotwords.clone());
        assert_eq!(p.target(), Decoding::Greedy);
        hotwords.on.store(true, Relaxed);
        assert_eq!(p.target(), Decoding::Hotwords);
        p.decoding = Decoding::Unavailable;
        assert_eq!(p.target(), Decoding::Unavailable);
        hotwords.on.store(false, Relaxed);
        assert_eq!(p.target(), Decoding::Unavailable, "no rebuild when switching off");
        p.unload();
        assert_eq!(p.target(), Decoding::Greedy);
    }

    #[test]
    #[ignore]
    fn installed_parakeet_uses_hotwords_only_when_switched_on() {
        let dir = crate::paths::models_dir().join(quill_core::engines::AssetId::ParakeetTdt06bV3.key());
        let wav = crate::paths::eval_dir().with_file_name("EvalTerms").join("t03-okonkwo.wav");
        if !dir.join("tokens.txt").exists() || !wav.exists() {
            eprintln!("skipped: model or hotword clips missing");
            return;
        }
        let samples = crate::bench::read_wav(&wav).unwrap();
        let hotwords = Hotwords::default();
        let switch = hotwords.on.clone();
        let mut p = Parakeet::new(dir, 4, hotwords.clone());
        let request = TranscribeRequest { vocabulary_terms: vec!["AT&T".into(), "Okonkwo".into(), "Grafana".into()], language: None };

        p.load().unwrap();
        let off = p.transcribe(&samples, &request).unwrap();
        assert_eq!(p.decoding, Decoding::Greedy, "terms alone never start beam search");
        assert!(!off.text.contains("Okonkwo"), "greedy already gets it: {:?}", off.text);

        switch.store(true, Relaxed);
        assert!(!p.is_loaded(), "switching on asks for a reload");
        p.load().unwrap();
        assert_eq!(p.decoding, Decoding::Hotwords);
        assert!(!hotwords.unavailable.load(Relaxed));
        let on = p.transcribe(&samples, &request).unwrap();
        assert!(on.text.contains("Okonkwo"), "greedy: {:?}, hotwords: {:?}", off.text, on.text);

        switch.store(false, Relaxed);
        assert!(!p.is_loaded(), "switching off asks for a reload");
        p.load().unwrap();
        assert_eq!(p.decoding, Decoding::Greedy);
        p.unload();
        assert!(!p.is_loaded());
    }
}
