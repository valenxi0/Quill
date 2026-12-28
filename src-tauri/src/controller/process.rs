use std::ops::Range;
use std::sync::mpsc::{channel, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use quill_core::context::AppContext;
use quill_core::errors::DictationError;
use quill_core::pipeline::{cleanup_note, prepare, process_segment, CleanError, Cleaner, DeliveryOptions, Recipe, SegmentResult};
use quill_core::text::directive::Directive;
use quill_core::settings::CleanupLevel;
use quill_core::state::Phase;
use quill_core::text::finish::join_seams;
use quill_core::text::vocabulary::for_app;

use crate::engines::{carry_on, Access, EngineCleaner, TranscribeRequest, Transcript};
use crate::platform::spelling;

use super::{Controller, Job, Metrics, SessionConfig};

impl Controller {
    /// One worker per session processes segments one at a time, in order.
    pub(super) fn spawn_worker(self: &Arc<Self>, cfg: SessionConfig) -> Sender<Job> {
        let (tx, rx) = channel::<Job>();
        let me = self.clone();
        std::thread::Builder::new()
            .name("quill-dictation".into())
            .spawn(move || {
                if !cfg.recipe.vocabulary.is_empty() {
                    spelling::load_for_this_thread();
                }
                let mut heard: Vec<Transcript> = Vec::new();
                let mut metrics = Metrics::default();
                let mut early = std::collections::HashMap::new();
                let mut failure: Option<DictationError> = None;
                for job in rx {
                    if !me.is_current(cfg.generation) {
                        return;
                    }
                    match job {
                        Job::Segment { samples, piece } => {
                            if failure.is_some() {
                                continue;
                            }
                            let recognize = |r: Range<usize>| me.recognize(&cfg, &samples[r.start - piece.from..r.end - piece.from], &mut metrics);
                            match carry_on(&mut heard, &piece, recognize) {
                                Ok(()) => {
                                    if let Some(c) = &cfg.preview_committed {
                                        *c.lock() = heard.iter().map(|h| h.text.clone()).collect();
                                    }
                                }
                                Err(e) => failure = Some(e),
                            }
                        }
                        Job::Finish { samples, stopped, stop, audio_seconds, rms_dbfs } => {
                            metrics.audio_seconds = audio_seconds;
                            metrics.stop_ms = ms(stop);
                            metrics.recognized_ms = ms(stopped.elapsed());
                            if let Some(e) = failure.take() {
                                me.fail_session(cfg.generation, e);
                                return;
                            }
                            let result = me.clean(&cfg, &heard, &mut metrics);
                            me.deliver(&cfg, result, &samples, metrics, stopped, rms_dbfs);
                            return;
                        }
                        Job::SketchPiece(range, audio) => {
                            // A late job can be skipped. Finish retries misses and changed cuts.
                            if me.phase() == Phase::Recording {
                                if let Ok(h) = me.recognize(&cfg, &audio, &mut metrics) {
                                    early.insert(range, h);
                                }
                            }
                        }
                        Job::Sketch { samples, speech, session, fallback, stopped } => {
                            let capture = session.finish(fallback);
                            me.deliver_sketch(&cfg, &samples, speech.as_ref(), capture, &session.settings, stopped, early, metrics);
                            return;
                        }
                    }
                }
            })
            .expect("spawn dictation worker");
        tx
    }

    /// Recognize one stretch of audio. Long dictations are recognized in
    /// pieces while they are spoken, cut at pauses.
    pub(super) fn recognize(self: &Arc<Self>, cfg: &SessionConfig, samples: &[f32], metrics: &mut Metrics) -> Result<Transcript, DictationError> {
        let request = TranscribeRequest { vocabulary_terms: cfg.vocabulary_terms.clone(), language: cfg.language.clone() };
        let start = Instant::now();
        let (result, access) = self
            .engines
            .with_recognizer(cfg.engine, |e| e.transcribe(samples, &request))
            .map_err(|message| DictationError::ModelLoadFailed { message })?;
        let transcript = result.map_err(|message| DictationError::RecognitionFailed { message })?;
        add_access(metrics, access);
        metrics.last_piece_ms = ms(start.elapsed().saturating_sub(access.total()));
        metrics.transcription_ms += metrics.last_piece_ms;
        metrics.pieces += 1;
        metrics.accelerator = self.engines.accelerator(cfg.engine).unwrap_or_default();
        if !self.is_current(cfg.generation) {
            return Err(DictationError::Cancelled);
        }
        Ok(transcript)
    }

    /// Clean what was heard as one text, so a pause the audio was cut at
    /// never ends a sentence the speaker meant to continue.
    pub(super) fn clean(self: &Arc<Self>, cfg: &SessionConfig, heard: &[Transcript], metrics: &mut Metrics) -> SegmentResult {
        let info = cfg.engine.info();
        let raw = join_seams(&heard.iter().map(|h| h.text.clone()).collect::<Vec<_>>());
        // One language for the whole text only when every piece agrees;
        // otherwise the text itself decides.
        let mut languages = heard.iter().map(|h| h.language.as_deref());
        let first = languages.next().flatten();
        let language = first.filter(|l| languages.all(|o| o == Some(*l)));
        if info.has_cleanup && cfg.recipe.cleans(&raw, language) {
            if let Ok((accelerator, access)) = self.engines.with_cleaner(|c| c.accelerator()) {
                add_access(metrics, access);
                metrics.cleanup_accelerator = accelerator;
            }
        }
        let post_start = Instant::now();
        let mut cleaner = HostCleaner { controller: self, generation: cfg.generation, time: Duration::ZERO, calls: 0, access: Access::default() };
        let result = process_segment(
            &raw,
            language,
            &cfg.recipe,
            if info.has_cleanup { Some(&mut cleaner as &mut dyn Cleaner) } else { None },
            self.itn.as_deref(),
        );
        let (cleanup, access) = (cleaner.time, cleaner.access);
        add_access(metrics, access);
        metrics.cleanup_ms += ms(cleanup);
        metrics.cleanup_calls += cleaner.calls;
        metrics.retries += result.retries;
        metrics.retry_ms += ms(result.retry_time);
        metrics.post_processing_ms += ms(post_start.elapsed().saturating_sub(cleanup + access.total()));
        metrics.cleanup_fallbacks += result.fallbacks();
        metrics.guard_restores += result.restored();
        result
    }

    /// Run a history entry's raw transcript through cleanup again at
    /// `level`. Uses S1-mini when it is installed, whatever the engine.
    pub fn redo(self: &Arc<Self>, raw: &str, level: CleanupLevel, app_exe: &str, context: AppContext) -> Result<(String, Option<String>), String> {
        if raw.trim().is_empty() {
            return Err("This entry has no raw transcript to redo.".into());
        }
        let has_cleanup = self.models.is_ready(quill_core::engines::AssetId::S1Mini);
        if level != CleanupLevel::Verbatim && !has_cleanup {
            return Err("Download Parakeet + S1-mini to redo with cleanup.".into());
        }
        let vd = self.stores.settings.get().voice_dictation;
        let recipe = Recipe {
            directive: Directive::for_recording(level, context, vd.formal_register),
            layout_cues: vd.layout_cues,
            context,
            writes_numbers: vd.writes_numbers,
            lowercase_casual: vd.lowercase_casual,
            vocabulary: for_app(&vd.vocabulary, app_exe),
            knows_word: Some(spelling::is_word),
        };
        if has_cleanup && recipe.cleans(raw, None) {
            let _ = self.engines.with_cleaner(|_| ());
        }
        let mut cleaner = EngineCleaner(&self.engines);
        let cleaner = has_cleanup.then_some(&mut cleaner as &mut dyn Cleaner);
        let result = process_segment(raw, None, &recipe, cleaner, self.itn.as_deref());
        let text = prepare(raw, &result.text, context, 0.0, &DeliveryOptions::default()).map_err(|e| e.to_string())?.text;
        let cleanup_note = cleanup_note(std::slice::from_ref(&result));
        Ok((text, cleanup_note))
    }
}

fn ms(d: Duration) -> u64 {
    d.as_millis() as u64
}

fn add_access(metrics: &mut Metrics, access: Access) {
    metrics.model_wait_ms += ms(access.waited);
    if let Some(load) = access.loaded {
        metrics.cold_start = true;
        metrics.model_load_ms = Some(metrics.model_load_ms.unwrap_or(0) + ms(load));
    }
}

/// A dictation's S1-mini: stops once the dictation is cancelled, and times
/// the calls.
struct HostCleaner<'a> {
    controller: &'a Arc<Controller>,
    generation: u64,
    time: Duration,
    calls: usize,
    access: Access,
}

impl Cleaner for HostCleaner<'_> {
    fn clean(&mut self, text: &str, directive: Directive, deadline: Instant) -> Result<String, CleanError> {
        if !self.controller.is_current(self.generation) {
            return Err(CleanError::Failed("cancelled".into()));
        }
        self.controller.advance(self.generation, Phase::Transcribing, Phase::Cleaning);
        let start = Instant::now();
        let result = self.controller.engines.with_cleaner(|c| c.clean(text, directive, deadline));
        let elapsed = start.elapsed();
        self.calls += 1;
        match result {
            Ok((r, access)) => {
                self.access.add(access);
                self.time += elapsed.saturating_sub(access.total());
                r
            }
            Err(e) => {
                self.time += elapsed;
                Err(CleanError::Failed(e))
            }
        }
    }
}
