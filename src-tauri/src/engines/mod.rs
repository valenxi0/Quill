//! Engines behind two small traits (section 2.2). The controller only sees
//! `SpeechEngine` and `TextCleaner`; adding an engine is a data change.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use quill_core::engines::{AssetId, EngineId, Recognizer, ENGINES};
use quill_core::pipeline::{CleanError, Cleaner};
use quill_core::text::directive::Directive;

use crate::models::ModelManager;

pub mod gpu;
#[cfg(feature = "whisper")]
mod whisper;
#[cfg(feature = "sherpa")]
mod sherpa;
#[cfg(feature = "sherpa")]
pub(crate) use sherpa::{hotword_vocab, parakeet_config, HOTWORDS_SCORE};
#[cfg(feature = "llama")]
pub(crate) mod s1;

#[derive(Debug, Clone, Default)]
pub struct TranscribeRequest {
    pub vocabulary_terms: Vec<String>,
    pub language: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Transcript {
    pub text: String,
    pub language: Option<String>,
}

pub trait SpeechEngine: Send {
    /// Idempotent; the cold path.
    fn load(&mut self) -> Result<(), String>;
    fn is_loaded(&self) -> bool;
    /// Takes audio of any length; padding and splitting are the engine's own.
    fn transcribe(&mut self, samples: &[f32], request: &TranscribeRequest) -> Result<Transcript, String>;
    fn unload(&mut self);
    /// "Vulkan", "CPU", "DirectML"…
    fn accelerator(&self) -> String;
}

pub trait TextCleaner: Send {
    fn load(&mut self) -> Result<(), String>;
    fn is_loaded(&self) -> bool;
    fn clean(&mut self, text: &str, directive: Directive, deadline: Instant) -> Result<String, CleanError>;
    fn unload(&mut self);
    /// "Vulkan" or "CPU", once loaded.
    fn accelerator(&self) -> String;
}

/// What getting hold of an engine cost, apart from using it.
#[derive(Debug, Clone, Copy, Default)]
pub struct Access {
    /// Blocked on another user of the engine, such as the warm-up loading it.
    pub waited: Duration,
    /// This call loaded the engine.
    pub loaded: Option<Duration>,
}

impl Access {
    pub fn add(&mut self, other: Access) {
        self.waited += other.waited;
        if let Some(load) = other.loaded {
            *self.loaded.get_or_insert_default() += load;
        }
    }

    pub fn total(&self) -> Duration {
        self.waited + self.loaded.unwrap_or_default()
    }
}

/// Unload engines after this long without a dictation.
pub const IDLE_UNLOAD: Duration = Duration::from_secs(10 * 60);

/// Parakeet and S1-mini split each step between their threads and wait for the
/// last one. On every core, one busy core holds up the whole step.
const SHARED_CORES: usize = 4;

type Shared<T> = Arc<Mutex<Option<Box<T>>>>;

/// Owns engine instances. Each sits behind its own mutex, so a warm-up and a
/// dictation that arrive together share one load instead of loading twice.
pub struct EngineHost {
    models: Arc<ModelManager>,
    pub threads: usize,
    /// For Parakeet and S1-mini.
    few_threads: usize,
    recognizers: Mutex<HashMap<EngineId, Shared<dyn SpeechEngine>>>,
    cleaner: Shared<dyn TextCleaner>,
    last_used: Mutex<Instant>,
    /// Engines whose recognizer is loaded, and ones loading right now.
    loaded: Mutex<HashSet<EngineId>>,
    loading: Mutex<HashSet<EngineId>>,
    hotwords: Hotwords,
}

#[derive(Clone, Default)]
pub struct Hotwords {
    pub on: Arc<AtomicBool>,
    pub unavailable: Arc<AtomicBool>,
}

impl EngineHost {
    pub fn new(models: Arc<ModelManager>, threads: usize) -> Arc<Self> {
        Self::with_few_threads(models, threads, threads.min(SHARED_CORES))
    }

    pub fn with_few_threads(models: Arc<ModelManager>, threads: usize, few_threads: usize) -> Arc<Self> {
        Arc::new(Self {
            models,
            threads,
            few_threads,
            recognizers: Mutex::new(HashMap::new()),
            cleaner: Arc::new(Mutex::new(None)),
            last_used: Mutex::new(Instant::now()),
            loaded: Mutex::new(HashSet::new()),
            loading: Mutex::new(HashSet::new()),
            hotwords: Hotwords::default(),
        })
    }

    pub fn set_hotwords(&self, on: bool) {
        self.hotwords.on.store(on, Relaxed);
    }

    pub fn hotwords_unavailable(&self) -> bool {
        self.hotwords.unavailable.load(Relaxed)
    }

    /// Whether this build can run the engine at all.
    pub fn supports(engine: EngineId) -> bool {
        match engine.info().recognizer {
            Recognizer::Whisper => cfg!(feature = "whisper"),
            Recognizer::Parakeet => cfg!(feature = "sherpa") && cfg!(feature = "llama"),
            Recognizer::Cohere => cfg!(feature = "sherpa"),
        }
    }

    fn create(&self, engine: EngineId) -> Result<Box<dyn SpeechEngine>, String> {
        let m = &self.models;
        let _ = (m, self.threads, self.few_threads);
        match engine {
            #[cfg(feature = "whisper")]
            EngineId::WhisperTiny => Ok(Box::new(whisper::Whisper::new(m.weights(AssetId::WhisperTinyEnglish), self.threads, false))),
            #[cfg(feature = "whisper")]
            EngineId::WhisperBase => Ok(Box::new(whisper::Whisper::new(m.weights(AssetId::WhisperBaseEnglish), self.threads, false))),
            #[cfg(feature = "whisper")]
            EngineId::WhisperTurbo => Ok(Box::new(whisper::Whisper::new(m.weights(AssetId::WhisperLargeV3Turbo), self.threads, true))),
            #[cfg(feature = "sherpa")]
            EngineId::ParakeetS1 => Ok(Box::new(sherpa::Parakeet::new(m.dir(AssetId::ParakeetTdt06bV3), self.few_threads, self.hotwords.clone()))),
            #[cfg(feature = "sherpa")]
            EngineId::CohereTranscribe => Ok(Box::new(sherpa::Cohere::new(m.dir(AssetId::CohereTranscribe), self.threads))),
            #[allow(unreachable_patterns)]
            _ => Err(format!("{} is not included in this build.", engine.info().title)),
        }
    }

    fn slot(&self, engine: EngineId) -> Shared<dyn SpeechEngine> {
        self.recognizers.lock().entry(engine).or_insert_with(|| Arc::new(Mutex::new(None))).clone()
    }

    /// Run `f` with the engine loaded. Returns the result and what getting
    /// the engine cost.
    pub fn with_recognizer<R>(
        &self,
        engine: EngineId,
        f: impl FnOnce(&mut dyn SpeechEngine) -> R,
    ) -> Result<(R, Access), String> {
        let slot = self.slot(engine);
        let asked = Instant::now();
        let mut guard = slot.lock();
        let mut access = Access { waited: asked.elapsed(), loaded: None };
        if guard.is_none() {
            *guard = Some(self.create(engine)?);
        }
        let e = guard.as_mut().expect("just created");
        if !e.is_loaded() {
            self.loading.lock().insert(engine);
            let start = Instant::now();
            let result = e.load();
            self.loading.lock().remove(&engine);
            if result.is_err() {
                self.loaded.lock().remove(&engine);
            }
            result?;
            access.loaded = Some(start.elapsed());
            self.loaded.lock().insert(engine);
        }
        *self.last_used.lock() = Instant::now();
        Ok((f(e.as_mut()), access))
    }

    pub fn recognizer_loaded(&self, engine: EngineId) -> bool {
        self.loaded.lock().contains(&engine)
    }

    pub fn is_loading(&self, engine: EngineId) -> bool {
        self.loading.lock().contains(&engine)
    }

    pub fn accelerator(&self, engine: EngineId) -> Option<String> {
        self.slot(engine).try_lock().and_then(|g| g.as_ref().map(|e| e.accelerator()))
    }

    fn create_cleaner(&self) -> Result<Box<dyn TextCleaner>, String> {
        #[cfg(feature = "llama")]
        {
            Ok(Box::new(s1::S1Mini::new(self.models.weights(AssetId::S1Mini), self.few_threads)))
        }
        #[cfg(not(feature = "llama"))]
        {
            Err("S1-mini is not included in this build.".into())
        }
    }

    pub fn with_cleaner<R>(&self, f: impl FnOnce(&mut dyn TextCleaner) -> R) -> Result<(R, Access), String> {
        let asked = Instant::now();
        let mut guard = self.cleaner.lock();
        let mut access = Access { waited: asked.elapsed(), loaded: None };
        if guard.is_none() {
            *guard = Some(self.create_cleaner()?);
        }
        let c = guard.as_mut().expect("just created");
        if !c.is_loaded() {
            let start = Instant::now();
            c.load()?;
            access.loaded = Some(start.elapsed());
        }
        *self.last_used.lock() = Instant::now();
        Ok((f(c.as_mut()), access))
    }

    /// Load everything `engine` needs, side by side.
    pub fn warm(&self, engine: EngineId) -> Result<(), String> {
        std::thread::scope(|s| {
            let cleaner = engine.info().has_cleanup.then(|| s.spawn(|| self.with_cleaner(|_| ())));
            self.with_recognizer(engine, |_| ())?;
            match cleaner.map(|c| c.join()) {
                Some(Ok(loaded)) => loaded.map(|_| ()),
                Some(Err(panic)) => std::panic::resume_unwind(panic),
                None => Ok(()),
            }
        })
    }

    /// Unload everything if idle long enough. Returns whether it did.
    pub fn unload_if_idle(&self) -> bool {
        if self.last_used.lock().elapsed() < IDLE_UNLOAD {
            return false;
        }
        self.unload_all();
        true
    }

    pub fn unload_all(&self) {
        for (engine, slot) in self.recognizers.lock().iter() {
            if let Some(mut g) = slot.try_lock() {
                if let Some(e) = g.as_mut() {
                    e.unload();
                }
                *g = None;
                self.loaded.lock().remove(engine);
            }
        }
        if let Some(mut g) = self.cleaner.try_lock() {
            if let Some(c) = g.as_mut() {
                c.unload();
            }
            *g = None;
        }
    }

    /// Let go of an asset's files, before they are removed or replaced.
    pub fn release(&self, asset: AssetId) {
        for engine in ENGINES.iter().filter(|e| e.assets.contains(&asset)) {
            self.evict(engine.id);
        }
        if asset == AssetId::S1Mini {
            self.evict_cleaner();
        }
    }

    pub fn evict(&self, engine: EngineId) {
        if let Some(slot) = self.recognizers.lock().remove(&engine) {
            // An in-flight dictation keeps its own handle and finishes first.
            if let Some(mut g) = slot.try_lock() {
                if let Some(e) = g.as_mut() {
                    e.unload();
                }
            }
        }
        self.loaded.lock().remove(&engine);
    }

    pub fn evict_cleaner(&self) {
        if let Some(mut g) = self.cleaner.try_lock() {
            if let Some(c) = g.as_mut() {
                c.unload();
            }
            *g = None;
        }
    }
}

/// The host's S1-mini as the pipeline's `Cleaner`.
pub struct EngineCleaner<'a>(pub &'a EngineHost);

impl Cleaner for EngineCleaner<'_> {
    fn clean(&mut self, text: &str, directive: Directive, deadline: Instant) -> Result<String, CleanError> {
        self.0.with_cleaner(|c| c.clean(text, directive, deadline)).map_err(CleanError::Failed).and_then(|(r, _)| r)
    }
}

#[cfg(all(test, feature = "llama"))]
mod cleanup_eval;

#[cfg(all(test, feature = "sherpa"))]
mod tests {
    use super::*;

    #[test]
    #[ignore = "needs the installed Parakeet and S1-mini weights"]
    fn load_timing() {
        let models = ModelManager::new(crate::paths::models_dir(), || {});
        // The first round fills Windows' file cache.
        for round in 0..3 {
            let host = EngineHost::new(models.clone(), 8);
            let start = Instant::now();
            host.with_recognizer(EngineId::ParakeetS1, |_| ()).unwrap();
            let recognizer = start.elapsed();
            host.with_cleaner(|_| ()).unwrap();
            let one_by_one = start.elapsed();
            host.unload_all();
            let host = EngineHost::new(models.clone(), 8);
            let start = Instant::now();
            host.warm(EngineId::ParakeetS1).unwrap();
            println!("round {round}: recognizer {recognizer:?}, one by one {one_by_one:?}, side by side {:?}", start.elapsed());
        }
    }

    #[test]
    #[ignore = "needs the installed Parakeet weights"]
    fn waiting_for_the_warm_up_is_told_apart_from_loading() {
        let models = ModelManager::new(crate::paths::models_dir(), || {});
        let host = EngineHost::new(models, crate::platform::system::inference_threads());
        let warm = host.clone();
        let warm = std::thread::spawn(move || warm.with_recognizer(EngineId::ParakeetS1, |_| ()).unwrap().1);
        while !host.is_loading(EngineId::ParakeetS1) {
            std::thread::sleep(Duration::from_millis(5));
        }
        let ((), waiting) = host.with_recognizer(EngineId::ParakeetS1, |_| ()).unwrap();
        let loading = warm.join().unwrap();
        println!("warm-up {loading:?}, dictation {waiting:?}");
        assert!(loading.loaded.is_some() && waiting.loaded.is_none());
        assert!(waiting.waited > Duration::from_millis(100));
    }
}
