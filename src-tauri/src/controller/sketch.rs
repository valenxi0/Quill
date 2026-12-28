use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

use quill_core::context::AppContext;
use quill_core::errors::DictationError;
use quill_core::pipeline::SegmentResult;
use quill_core::segments::split;
use quill_core::settings::{SketchCapture, SketchSettings};
use quill_core::sketch::{self as qs, FrameLine, MomentKind};
use quill_core::state::Phase;
use quill_core::text::finish::join;
use quill_core::speech::{has_speech, SpeechMap, SAMPLE_RATE};
use quill_core::text::spoken::paste_chunks;

use crate::engines::Transcript;
use crate::platform::{paste, uia};

use super::deliver::paste_in_pieces;
use super::{Controller, DictationView, Job, Metrics, SessionConfig};

fn parts(samples: &[f32], range: Range<usize>) -> impl Iterator<Item = Range<usize>> {
    let start = range.start;
    split(&samples[range], 20.0).into_iter().map(move |r| start + r.start..start + r.end)
}

/// Leave a margin for the pause search and never decode the growing tail.
pub(super) fn completed_parts(samples: &[f32], marks: &[(usize, usize)]) -> Vec<Range<usize>> {
    let cuts = qs::cuts(marks, samples);
    qs::pieces(samples.len(), &cuts).into_iter()
        .flat_map(|r| parts(samples, r))
        .filter(|r| r.end + SAMPLE_RATE <= samples.len())
        .collect()
}

#[derive(Default)]
pub(super) struct SketchAhead {
    audio: Vec<f32>,
    scheduled: HashSet<Range<usize>>,
}

impl SketchAhead {
    // Only the new tail is copied under the microphone lock. Reallocation,
    // cut selection and speech checks happen after releasing both locks.
    pub(super) fn tail(&self, samples: &[f32]) -> Vec<f32> {
        samples[self.audio.len()..].to_vec()
    }

    pub(super) fn next(
        &mut self,
        tail: &[f32],
        marks: &[(usize, usize)],
        speech: Option<&SpeechMap>,
    ) -> Option<Job> {
        self.audio.extend_from_slice(tail);
        completed_parts(&self.audio, marks).into_iter().find_map(|r| {
            if self.scheduled.contains(&r) || !has_speech(&self.audio[r.clone()])
                || speech.is_some_and(|map| !map.has_speech(&r)) {
                return None;
            }
            self.scheduled.insert(r.clone());
            Some(Job::SketchPiece(r.clone(), self.audio[r].to_vec()))
        })
    }
}

fn batch_target(exe: &str) -> bool {
    ["T3 Code.exe", "T3 Code (Nightly).exe"].iter().any(|name| exe.eq_ignore_ascii_case(name))
}

// None means no keys were attempted and individual images are still safe.
fn batch_paste(write: impl FnOnce() -> Option<u32>, send: impl FnOnce(u32) -> bool) -> Option<(u32, bool)> {
    write().map(|sequence| (sequence, send(sequence)))
}

impl Controller {
    /// The Sketch shortcut: start a Sketch, or finish the one running.
    pub fn sketch(self: &Arc<Self>) {
        if self.sketch_running() {
            self.stop();
            return;
        }
        if !self.stores.settings.read(|s| s.sketch.enabled) || self.phase().is_busy() {
            return;
        }
        let Some(monitor) = crate::platform::screen::monitor_under_pointer() else { return };
        self.start_session(Some(monitor), false);
    }

    /// The Sketch bar's buttons and Ctrl+Z.
    pub fn sketch_action(self: &Arc<Self>, action: &str) {
        match action {
            "cancel" if self.sketch_running() => self.cancel(),
            "finish" if self.sketch_running() => self.stop(),
            "pen" | "undo" => {
                if let Some(session) = self.active_sketch() {
                    if action == "pen" { session.toggle_pen() } else { session.undo() }
                }
            }
            _ => {}
        }
    }

    // Keep the session locked until we check startup. Otherwise publication
    // could land between the two checks and swallow a finish or cancel.
    fn sketch_running(&self) -> bool {
        let slot = self.session.lock();
        slot.as_ref().map_or_else(
            || self.starting.lock().as_ref().is_some_and(|s| s.sketch && !s.cancelled),
            |s| s.sketch.is_some(),
        )
    }

    pub fn sketch_view(&self) -> Option<crate::sketch::SketchView> {
        self.active_sketch().map(|s| s.view())
    }

    fn active_sketch(&self) -> Option<Arc<crate::sketch::Session>> {
        self.session.lock().as_ref()?.sketch.clone()
    }

    /// Transcribes the pieces between marks, stitches them with the mark
    /// numbers, draws the marks onto their screenshots, and pastes both into
    /// the field the Sketch was started from: images first, then the text.
    pub(super) fn deliver_sketch(
        self: &Arc<Self>,
        cfg: &SessionConfig,
        samples: &[f32],
        speech: Option<&SpeechMap>,
        capture: crate::sketch::Capture,
        settings: &SketchSettings,
        stopped: Instant,
        mut early: HashMap<Range<usize>, Transcript>,
        mut metrics: Metrics,
    ) {
        if !self.is_current(cfg.generation) {
            return;
        }
        let seconds = samples.len() as f64 / SAMPLE_RATE as f64;
        metrics.audio_seconds = seconds;
        metrics.sketch = true;
        // Marks, clicks and settled screen changes, cut down to the
        // screenshots worth sending.
        let moments = qs::pick(capture.moments, seconds);
        let anchors = qs::anchors(&moments);
        let marks: Vec<(usize, usize)> = anchors.iter().enumerate().map(|(i, a)| (i, a.sample)).collect();
        let cuts = qs::cuts(&marks, samples);
        let rate = SAMPLE_RATE as f64;
        // A single screenshot of an untouched screen needs no list.
        let listed = moments.len() > 1 || moments.iter().any(|m| m.kind != MomentKind::Start);
        let frames: Vec<FrameLine> = if listed {
            moments
                .iter()
                .map(|m| FrameLine { time: m.sample as f64 / rate, tag: m.tag(), place: m.place.description() })
                .collect()
        } else {
            Vec::new()
        };
        let marked = moments.iter().any(|m| !m.strokes.is_empty());
        let format = settings.paste;
        // Rendering and encoding can overlap the remaining speech. Only the
        // delivery worker may write files, after checking cancellation.
        let render = std::thread::spawn(move || crate::sketch_store::Album::render(moments, listed, format));
        let mut results: Vec<SegmentResult> = Vec::new();
        let mut texts: Vec<String> = Vec::new();
        for range in qs::pieces(samples.len(), &cuts) {
            let piece = &samples[range.clone()];
            let voiced = speech.is_none_or(|m| m.has_speech(&range));
            if !voiced || !has_speech(piece) {
                texts.push(String::new());
                continue;
            }
            // Long stretches between marks are recognized in pause-aware
            // parts, then cleaned together.
            let mut heard = Vec::new();
            for part in parts(samples, range) {
                if let Some(h) = early.remove(&part) {
                    heard.push(h);
                    continue;
                }
                match self.recognize(cfg, &samples[part], &mut metrics) {
                    Ok(h) => heard.push(h),
                    Err(e) => return self.fail_session(cfg.generation, e),
                }
            }
            let r = self.clean(cfg, &heard, &mut metrics);
            texts.push(r.text.clone());
            results.push(r);
        }
        if !self.is_current(cfg.generation) {
            return;
        }
        let raw = join(&results.iter().map(|r| r.raw.clone()).collect::<Vec<_>>());
        let spoke = !raw.trim().is_empty();
        if !spoke && !marked {
            return self.fail_session(cfg.generation, DictationError::NoSpeech);
        }
        let body = qs::compose(&texts, &cuts, &anchors, &frames);

        let rendered = render.join();
        if !self.is_current(cfg.generation) {
            return;
        }
        let failed = rendered.is_err() || capture.missing_marks;
        let album = rendered.unwrap_or_default();
        let encoded = album.attachments(format);
        let failed = failed || (encoded.is_empty() && settings.capture == SketchCapture::Automatic);
        let saved = album.save();
        let save_failed = !encoded.is_empty() && saved.is_none();
        let m = capture.monitor;
        let folder = saved.as_ref().map(|p| p.to_string_lossy());
        let header = qs::header(seconds, folder.as_deref(), Some((m.width as u32, m.height as u32, m.scale)));
        let text = if encoded.is_empty() {
            body.clone()
        } else if listed {
            format!("{header}\n{}\n{body}", qs::preamble(format))
        } else {
            format!("{header}\n{body}")
        };
        if !self.is_current(cfg.generation) {
            return;
        }

        // Copied first, with the screenshot folder in the text, so nothing
        // is lost if the paste can't happen.
        *self.last_paste.lock() = Some(quill_core::text::continuation::LastPaste::delivered(text.clone(), cfg.target.clone()));
        if !paste::set_clipboard_text(&text) {
            return self.fail_session(cfg.generation, DictationError::ClipboardFailed);
        }
        if failed {
            return self.fail_session(cfg.generation, DictationError::ScreenCaptureFailed);
        }
        metrics.stop_to_clipboard_ms = stopped.elapsed().as_millis() as u64;
        let still_current = || self.is_current(cfg.generation);
        let terminal = cfg.recipe.context == AppContext::Terminal;
        // A GUI composer takes PNG data as an attachment; a terminal agent
        // such as Claude Code takes a pasted image path.
        let mut pasted = still_current() && cfg.target.is_alive() && paste::focus(&cfg.target).is_some();
        // Clicks while sketching move focus around the app; put it back in
        // the field the Sketch started from.
        if let (true, Some(id)) = (pasted, cfg.target.element_id) {
            if uia::run(400, move |u| u.set_focus(id)) == Some(true) {
                std::thread::sleep(Duration::from_millis(150));
            }
        }
        let batch = saved.as_ref().filter(|_| {
            pasted && !terminal && encoded.len() > 1 && batch_target(&cfg.target.exe)
                && paste::original_window_active(&cfg.target)
                && std::env::var("QUILL_SKETCH_FILE_PASTE").as_deref() == Ok("1")
        }).and_then(|folder| {
            let files: Vec<_> = encoded.iter().map(|shot| folder.join(&shot.name)).collect();
            batch_paste(
                || {
                    if !still_current() || !cfg.target.is_alive() {
                        return None;
                    }
                    paste::set_clipboard_files(&files)
                },
                |sequence| {
                    let ready = || still_current() && paste::original_window_active(&cfg.target) && paste::clipboard_unchanged(sequence);
                    let sent = ready() && paste::paste(&cfg.target, ready).is_some();
                    if sent {
                        std::thread::sleep(Duration::from_millis(800));
                    }
                    sent
                },
            )
        });
        if let Some((sequence, sent)) = batch {
            if !paste::clipboard_unchanged(sequence) {
                return self.fail_session(cfg.generation, DictationError::ClipboardFailed);
            }
            pasted = sent && paste::original_window_active(&cfg.target);
        } else if pasted {
            for shot in encoded {
                if !still_current() {
                    return;
                }
                if !cfg.target.is_alive() {
                    pasted = false;
                    break;
                }
                let written = if terminal {
                    saved.as_ref().is_some_and(|p| paste::set_clipboard_text(&p.join(&shot.name).to_string_lossy()))
                } else {
                    paste::set_clipboard_image(&shot.png, shot.image.width, shot.image.height, &shot.image.rgba)
                };
                if !written || paste::paste(&cfg.target, || still_current() && cfg.target.is_alive()).is_none() {
                    pasted = false;
                    break;
                }
                // Electron reads the clipboard after the key event; give it
                // time before the clipboard changes under it.
                std::thread::sleep(Duration::from_millis(if terminal { 250 } else { 400 }));
            }
        }
        if pasted {
            let chunks = if terminal && cfg.splits_terminal_pastes { paste_chunks(&text) } else { vec![text.clone()] };
            pasted = paste_in_pieces(&cfg.target, &chunks, || still_current() && cfg.target.is_alive(), paste::set_clipboard_text).is_some();
        }
        if !still_current() {
            return;
        }
        // Leave the whole text on the clipboard.
        let copied = paste::set_clipboard_text(&text);
        let outcome = match (pasted, copied, save_failed) {
            (false, false, _) => return self.fail_session(cfg.generation, DictationError::ClipboardFailed),
            (true, false, _) => "Pasted, clipboard update failed",
            (true, true, true) => "Pasted, images not saved",
            (false, true, true) => "Text copied, images not saved",
            (true, true, false) => "Sketch pasted",
            (false, true, false) => "Copied only",
        };
        let release_to_paste = stopped.elapsed();
        let shown = self.outcome(
            Some(cfg.generation),
            DictationView {
                phase: Phase::Completed,
                outcome: Some(outcome.into()),
                context: cfg.recipe.context,
                ..Default::default()
            },
        );
        if !shown {
            return;
        }
        // History and stats get what was said; nothing is learned from a
        // Sketch's field.
        self.record(cfg, &results, &raw, &body, samples, metrics, release_to_paste, false);
        self.shell.state_changed();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_paste_only_falls_back_before_keys() {
        assert!(batch_target("T3 Code (Nightly).exe"));
        assert!(!batch_target("T3 Code Helper.exe"));
        assert!(!batch_target("explorer.exe"));
        assert_eq!(batch_paste(|| None, |_| panic!("unexpected paste")), None);
        assert_eq!(batch_paste(|| Some(42), |_| false), Some((42, false)));
        assert_eq!(batch_paste(|| Some(42), |seq| seq == 42), Some((42, true)));
    }

    #[test]
    fn early_audio_appends_only_new_samples_and_rechecks_vad() {
        let mut ahead = SketchAhead::default();
        let audio = vec![0.2; 12 * SAMPLE_RATE];
        let marks = [(0, 4 * SAMPLE_RATE)];
        let first = ahead.tail(&audio[..8 * SAMPLE_RATE]);
        assert!(ahead.next(&first, &marks, Some(&SpeechMap::default())).is_none());
        let tail = ahead.tail(&audio);
        assert_eq!(tail.len(), 4 * SAMPLE_RATE);
        let Some(Job::SketchPiece(range, piece)) = ahead.next(&tail, &marks, None) else { panic!() };
        assert_eq!(range, 0..4 * SAMPLE_RATE);
        assert_eq!(piece, audio[range]);
        assert!(ahead.next(&[], &marks, None).is_none());
        assert_eq!(ahead.audio, audio);
    }

    #[test]
    fn sketch_reuses_only_complete_unchanged_ranges() {
        let s = SAMPLE_RATE;
        let audio = vec![0.2; 25 * s];
        let before = completed_parts(&audio[..10 * s], &[(0, 4 * s), (1, 8 * s)]);
        assert_eq!(before, [0..4 * s, 4 * s..8 * s]);
        let after = completed_parts(&audio[..12 * s], &[(0, 4 * s), (1, 9 * s)]);
        assert_eq!(after, [0..4 * s, 4 * s..9 * s]);
        assert!(before.contains(&after[0]) && !before.contains(&after[1]));
        assert!(completed_parts(&audio[..10 * s], &[]).is_empty());
        assert_eq!(completed_parts(&audio, &[]), [0..20 * s]);
    }
}
