use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use quill_core::context::classify;
use quill_core::engines::{recognition_language, Recognizer};
use quill_core::errors::DictationError;
use quill_core::pipeline::{protected_terms, Recipe};
use quill_core::segments::EarlySegmenter;
use quill_core::speech::{has_speech, rms_dbfs, SAMPLE_RATE};
use quill_core::text::continuation::continuation;
use quill_core::text::directive::Directive;
use quill_core::settings::{level_for_app, CleanupLevel, Settings};
use quill_core::state::{Action, Binding, Input, Phase};
use quill_core::text::vocabulary::{app_terms_first, for_app, vocabulary_terms};

use crate::audio::{AudioError, Recording};
use crate::engines::{EngineHost, TranscribeRequest};
use crate::platform::spelling;
use crate::platform::system::{microphone_permission, MicPermission};
use crate::platform::target;
use crate::vad::Vad;

use super::{Controller, DictationView, Job, NotReady, Preview, Session, SessionConfig, Startup};

impl Startup {
    fn can_publish(&self, phase: Phase, current: bool) -> bool {
        !self.cancelled && current && phase == Phase::Recording
    }
}

impl Controller {
    pub fn on_hotkey(self: &Arc<Self>, input: Input, binding: Option<Binding>, at: u64) -> Option<u64> {
        let (mode, lone) = self.stores.settings.read(|s| {
            let vd = &s.voice_dictation;
            let key = match binding {
                Some(Binding::Dictate) => Some(vd.hotkey),
                Some(Binding::Raw) => vd.raw_hotkey,
                None => None,
            };
            (vd.activation_mode, key.is_some_and(|k| k.is_lone_modifier()))
        });
        let (act, deadline) = {
            let mut shortcut = self.shortcut.lock();
            let phase = self.phase();
            if let (Some(b), Some((owner, generation))) = (binding, shortcut.owner) {
                if b != owner && phase.is_busy() && self.is_current(generation) {
                    return shortcut.machine.deadline();
                }
            }
            shortcut.machine.on(mode, lone, binding.unwrap_or(Binding::Dictate), input, at, phase)
        };
        match act {
            Action::Start(by) => {
                self.start_session(None, by == Binding::Raw);
                if self.phase() == Phase::Recording {
                    self.shortcut.lock().owner = Some((by, self.generation.load(SeqCst)));
                }
            }
            Action::Stop => self.stop(),
            Action::Cancel => self.cancel(),
            Action::Discard => self.discard(),
            Action::Ignore => {}
        }
        deadline
    }

    /// Launcher commands (`quill://…`, `--toggle`, tray).
    pub fn command(self: &Arc<Self>, cmd: &str) {
        let phase = self.phase();
        match cmd {
            "start" if !phase.is_busy() => self.start(),
            "stop" if phase == Phase::Recording => self.stop(),
            "toggle" => {
                if phase == Phase::Recording {
                    self.stop()
                } else if !phase.is_busy() {
                    self.start()
                }
            }
            "cancel" => self.cancel(),
            "paste-last" if !phase.is_busy() => self.paste_last(),
            "sketch" => self.sketch(),
            _ => {}
        }
    }

    /// The first thing that keeps a dictation from starting.
    pub fn not_ready(&self, settings: &Settings) -> Option<NotReady> {
        if !settings.enabled {
            return Some(NotReady::Off);
        }
        let engine = settings.voice_dictation.engine;
        if !EngineHost::supports(engine) {
            return Some(NotReady::Unsupported);
        }
        let missing = self.models.missing(engine);
        if !missing.is_empty() {
            return Some(NotReady::ModelsMissing(missing));
        }
        if microphone_permission() == MicPermission::Denied {
            return Some(NotReady::MicDenied);
        }
        if !crate::audio::has_input_device() {
            return Some(NotReady::MicUnavailable);
        }
        None
    }

    fn readiness_error(&self, settings: &Settings) -> Option<DictationError> {
        let engine = settings.voice_dictation.engine.info().title;
        Some(match self.not_ready(settings)? {
            NotReady::Off => DictationError::FeatureOff,
            NotReady::Unsupported => DictationError::ModelLoadFailed { message: format!("{engine} is not available in this build.") },
            NotReady::ModelsMissing(assets) => {
                DictationError::ModelMissing { engine: engine.to_string(), downloads: assets.len() }
            }
            NotReady::MicDenied => DictationError::MicrophoneDenied,
            NotReady::MicUnavailable => DictationError::MicrophoneUnavailable,
        })
    }

    pub fn start(self: &Arc<Self>) {
        self.start_session(None, false);
    }

    /// One start at a time: the hotkey and a launcher may race.
    pub(super) fn start_session(self: &Arc<Self>, sketch: Option<crate::platform::screen::Monitor>, raw: bool) {
        {
            let mut startup = self.starting.lock();
            if startup.is_some() {
                return;
            }
            *startup = Some(Startup { sketch: sketch.is_some(), finish: false, cancelled: false });
        }
        self.start_inner(sketch, raw);
        *self.starting.lock() = None;
    }

    fn start_inner(self: &Arc<Self>, sketch: Option<crate::platform::screen::Monitor>, raw: bool) {
        if self.phase().is_busy() {
            return;
        }
        let settings = self.stores.settings.get();
        if let Some(e) = self.readiness_error(&settings) {
            self.fail(e);
            return;
        }
        // A new dictation stops the current correction watch.
        self.watch_generation.fetch_add(1, SeqCst);
        let vd = &settings.voice_dictation;

        // Capture the target while the microphone opens, so a slow UI
        // Automation lookup doesn't clip the first word.
        let fits_to_cursor = vd.fits_to_cursor;
        let capture = std::thread::spawn(move || target::capture(fits_to_cursor));
        let mic = crate::audio::Microphone { saved: vd.input_device.clone(), avoid_bluetooth: vd.avoid_bluetooth_mic };
        let recording = match Recording::start(mic) {
            Ok(r) => r,
            Err(e) => {
                let _ = capture.join();
                return self.fail(match e {
                    AudioError::Denied => DictationError::MicrophoneDenied,
                    AudioError::NoDevice | AudioError::Failed => DictationError::MicrophoneUnavailable,
                });
            }
        };
        let mut target = capture.join().unwrap_or_default();
        if sketch.is_none() {
            let last = self.last_paste.lock();
            let input = crate::platform::input_activity::count();
            if let Some(around) = continuation(last.as_ref(), &target, Instant::now(), input, fits_to_cursor, target.surroundings.as_ref()) {
                target.surroundings = Some(around);
            }
        }
        let context = classify(&target.exe, &target.focused_name, target.aumid.as_deref(), vd.adapts_to_app);
        let info = vd.engine.info();
        let vocabulary = for_app(&vd.vocabulary, &target.exe);
        let terms = if info.recognizer == Recognizer::Parakeet { app_terms_first(&vocabulary) } else { vocabulary_terms(&vocabulary) };
        self.engines.set_hotwords(vd.wants_hotwords());
        crate::engines::gpu::set_goes_first(vd.gpu_first);
        let protected = protected_terms(&vocabulary);
        let level = if raw { CleanupLevel::Verbatim } else { level_for_app(vd.cleanup_level, &vd.app_styles, &target.exe) };
        let recipe = Recipe {
            directive: Directive::for_recording(level, context, vd.formal_register),
            layout_cues: vd.layout_cues,
            context,
            writes_numbers: vd.writes_numbers,
            // A Sketch is cleaned mark by mark, often mid-sentence.
            lowercase_casual: vd.lowercase_casual || sketch.is_some(),
            vocabulary,
            knows_word: Some(spelling::is_word),
        };

        let mut generation = 0;
        let started = self.transition(|v| {
            if v.phase.is_busy() || self.starting.lock().as_ref().is_none_or(|start| start.cancelled) {
                return false;
            }
            generation = self.generation.fetch_add(1, SeqCst) + 1;
            *v = DictationView { phase: Phase::Recording, context, ..Default::default() };
            true
        });
        if !started {
            return;
        }

        let language = recognition_language(vd.engine, &vd.language, &self.preferred_languages);
        let preview = vd.live_preview.then(|| Preview {
            engine: vd.engine,
            request: TranscribeRequest { vocabulary_terms: terms.clone(), language: language.clone() },
            committed: Arc::new(Mutex::new(Vec::new())),
            busy: Arc::new(AtomicBool::new(false)),
            next_at: Instant::now() + Duration::from_millis(900),
            covered: 0,
        });
        let config = SessionConfig {
            generation,
            engine: vd.engine,
            language,
            vocabulary_terms: terms,
            recipe,
            level: quill_core::context::effective_level(level, context),
            target,
            history_at_start: vd.history_enabled,
            recordings_at_start: vd.keeps_recordings(),
            spoken_enter: vd.spoken_enter,
            splits_terminal_pastes: vd.splits_terminal_pastes,
            protected,
            preview_committed: preview.as_ref().map(|p| p.committed.clone()),
        };
        let cancelled = || !self.is_current(generation) || self.starting.lock().as_ref().is_none_or(|s| s.cancelled);
        if cancelled() {
            return;
        }
        let worker = self.spawn_worker(config);
        let clock = recording.sample_clock();
        let sketch = if let Some(monitor) = sketch {
            match crate::sketch::Session::start(self.shell.clone(), monitor, settings.sketch.clone(), clock) {
                Ok(session) => Some(session),
                Err(e) => {
                    log::warn!("sketch: {e}");
                    self.cancel();
                    return;
                }
            }
        } else {
            None
        };
        if cancelled() {
            if let Some(sketch) = sketch {
                sketch.cancel();
            }
            return;
        }
        let session = Session {
            generation,
            sketch: sketch.clone(),
            recording: Some(recording),
            segmenter: EarlySegmenter::default(),
            worker,
            vad: None,
            preview,
            _other_audio: crate::platform::other_audio::hold(generation, vd.other_audio, vd.lower_to_percent),
            _mute_key: (vd.mute_key && !cancelled()).then(crate::platform::mute_key::hold),
        };

        // Publish both handles together. Cancel can run while hooks are being installed.
        {
            let phase = self.phase.lock();
            let publish = self.starting.lock().as_ref()
                .is_some_and(|start| start.can_publish(phase.phase, self.is_current(generation)));
            if !publish {
                drop(phase);
                if let Some(sketch) = &session.sketch {
                    sketch.cancel();
                }
                return;
            }
            if let Some(h) = &self.hook {
                h.set_sketching(session.sketch.is_some());
            }
            *self.session.lock() = Some(session);
        }
        if self.starting.lock().as_ref().is_some_and(|start| start.finish) {
            self.stop();
            return;
        }

        // Newly created windows immediately request sketch_state.
        if let Some(sketch) = sketch {
            sketch.show();
        }

        // Warm the engine so the load overlaps the speech. A failure is kept
        // for Settings and never flashed while the user is talking.
        let me = self.clone();
        let engine = vd.engine;
        std::thread::spawn(move || {
            if let Err(e) = me.engines.warm(engine) {
                *me.warm_error.lock() = Some(e);
            }
            me.shell.state_changed();
        });
        self.spawn_monitor(generation);
    }

    /// Publishes the level ~12 times a second, feeds the voice activity
    /// detector, cuts early segments once a second, runs the live preview,
    /// and stops at the 10-minute cap.
    fn spawn_monitor(self: &Arc<Self>, generation: u64) {
        let me = self.clone();
        std::thread::spawn(move || {
            // Loaded here, so a slow load never delays the recording.
            let vad = Vad::new();
            if let Some(s) = me.session.lock().as_mut().filter(|s| s.generation == generation) {
                s.vad = vad;
            }
            let mut last_segment_check = Instant::now();
            let mut ahead = super::sketch::SketchAhead::default();
            loop {
                std::thread::sleep(Duration::from_millis(83));
                if !me.is_current(generation) || me.phase() != Phase::Recording {
                    return;
                }
                let full;
                let mut pending = None;
                {
                    let mut guard = me.session.lock();
                    let Some(s) = guard.as_mut().filter(|s| s.generation == generation) else { return };
                    let Some(rec) = s.recording.as_ref() else { return };
                    me.shell.level(rec.level());
                    full = rec.is_full();
                    if let Some(vad) = s.vad.as_mut() {
                        let fed = vad.fed();
                        let new = rec.with_samples(|samples| samples[fed.min(samples.len())..].to_vec());
                        vad.accept(&new);
                    }
                    if let Some(sketch) = &s.sketch {
                        if !full && last_segment_check.elapsed() >= Duration::from_secs(1) {
                            last_segment_check = Instant::now();
                            let tail = rec.with_samples(|samples| ahead.tail(samples));
                            pending = Some((sketch.clone(), tail, s.vad.as_ref().map(|v| v.map.clone())));
                        }
                    } else if last_segment_check.elapsed() >= Duration::from_secs(1) {
                        last_segment_check = Instant::now();
                        let segmenter = &mut s.segmenter;
                        let vad = s.vad.as_ref();
                        let job = rec.with_samples(|samples| {
                            let range = segmenter.poll(samples)?;
                            // A stretch with no speech is never recognized.
                            let has_speech = vad.is_none_or(|v| v.map.has_speech(&range));
                            let piece = segmenter.with_context(range, has_speech)?;
                            Some(Job::Segment { samples: samples[piece.from..piece.end].to_vec(), piece })
                        });
                        if let Some(job) = job {
                            let _ = s.worker.send(job);
                        }
                    }
                    me.poll_preview(generation, s);
                }
                if let Some((sketch, tail, speech)) = pending {
                    let marks = sketch.provisional_marks();
                    if let Some(job) = ahead.next(&tail, &marks, speech.as_ref()) {
                        let guard = me.session.lock();
                        let Some(s) = guard.as_ref().filter(|s| s.generation == generation) else { return };
                        let _ = s.worker.send(job);
                    }
                }
                if full {
                    me.stop();
                    return;
                }
            }
        });
    }

    pub fn stop(self: &Arc<Self>) {
        let stopped = Instant::now();
        let mut s = {
            let mut slot = self.session.lock();
            let Some(s) = slot.take() else {
                if let Some(start) = self.starting.lock().as_mut() {
                    start.finish = true;
                }
                return;
            };
            if let Some(h) = &self.hook {
                h.set_sketching(false);
            }
            s
        };
        if !self.is_current(s.generation) {
            if let Some(sketch) = s.sketch {
                sketch.cancel();
            }
            return;
        }
        let Some(rec) = s.recording.take() else { return };
        let samples = rec.stop();
        let audio_seconds = samples.len() as f64 / SAMPLE_RATE as f64;
        if let Some(session) = s.sketch {
            let fallback = session.freeze();
            let speech = s.vad.as_mut().map(|v| v.finish(&samples).clone());
            self.advance(s.generation, Phase::Recording, Phase::Transcribing);
            let _ = s.worker.send(Job::Sketch { samples, speech, session, fallback, stopped });
            return;
        }
        if !has_speech(&samples) {
            self.fail_session(s.generation, DictationError::NoSpeech);
            return;
        }
        let speech = s.vad.as_mut().map(|v| v.finish(&samples).clone());
        if speech.as_ref().is_some_and(|m| !m.has_speech(&(0..samples.len()))) {
            self.fail_session(s.generation, DictationError::NoSpeech);
            return;
        }
        self.advance(s.generation, Phase::Recording, Phase::Transcribing);
        let last = s.segmenter.last_piece(&samples, speech.as_ref());
        if let Some(piece) = last.and_then(|range| s.segmenter.last_with_context(range)) {
            let _ = s.worker.send(Job::Segment { samples: samples[piece.from..piece.end].to_vec(), piece });
        }
        let rms_dbfs = rms_dbfs(&samples);
        let _ = s.worker.send(Job::Finish { samples, stopped, stop: stopped.elapsed(), audio_seconds, rms_dbfs });
    }

    pub fn discard(self: &Arc<Self>) {
        let mut detached = None;
        self.transition(|v| {
            let mut slot = self.session.lock();
            if v.phase != Phase::Recording || slot.as_ref().is_none_or(|s| s.sketch.is_some()) {
                return false;
            }
            detached = slot.take();
            self.generation.fetch_add(1, SeqCst);
            self.outcome_seq.fetch_add(1, SeqCst);
            *v = DictationView::default();
            true
        });
        drop(detached);
    }

    pub fn cancel(self: &Arc<Self>) {
        // Invalidate every in-flight step under the phase lock, so no stale
        // step can move the phase afterwards.
        let view = self.error_view(&DictationError::Cancelled);
        let mut seq = 0;
        let mut detached = None;
        let cancelled = self.transition(|v| {
            if let Some(start) = self.starting.lock().as_mut() {
                start.cancelled = true;
            }
            if !v.phase.is_busy() {
                return false;
            }
            self.generation.fetch_add(1, SeqCst);
            seq = self.outcome_seq.fetch_add(1, SeqCst) + 1;
            detached = self.session.lock().take();
            if let Some(h) = &self.hook {
                h.set_sketching(false);
            }
            *v = view;
            true
        });
        if !cancelled {
            return;
        }
        if let Some(s) = detached {
            if let Some(sketch) = s.sketch {
                sketch.cancel();
            }
            drop(s.recording);
        }
        self.idle_after(Phase::Cancelled.hold().unwrap_or_default(), seq);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancel_wins_over_finish_during_setup() {
        let mut start = Startup { sketch: true, finish: true, cancelled: false };
        assert!(start.can_publish(Phase::Recording, true));
        assert!(!start.can_publish(Phase::Cancelled, true));
        assert!(!start.can_publish(Phase::Recording, false));
        start.cancelled = true;
        assert!(!start.can_publish(Phase::Recording, true));
    }
}
