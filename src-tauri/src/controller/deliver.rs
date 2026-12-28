use std::cell::Cell;
use std::sync::Arc;
use std::time::{Duration, Instant};

use quill_core::context::AppContext;
use quill_core::errors::DictationError;
use quill_core::pipeline::{prepare, DeliveryOptions, SegmentResult};
use quill_core::state::Phase;
use quill_core::text::continuation::{same_window, LastPaste, SameWindow};
use quill_core::text::spoken::paste_chunks;

use crate::platform::{input_activity, paste, target};

use super::{Controller, DictationView, Metrics, SessionConfig};

impl SameWindow for target::Target {
    fn same_window(&self, other: &Self) -> bool {
        same_window(self.hwnd, &self.exe, other.hwnd, &other.exe)
    }
}

/// A transcript on the clipboard, and what it replaced.
struct OnClipboard {
    saved: Option<paste::SavedClipboard>,
    sequence: u32,
}

impl OnClipboard {
    // Even a failed write can change the clipboard. Restore only over our
    // latest change, including when cancellation interrupts a split paste.
    fn track_write(&mut self, result: Result<u32, paste::WriteFailed>) -> bool {
        self.sequence = match result {
            Ok(sequence) | Err(paste::WriteFailed::Emptied { sequence }) => sequence,
            Err(paste::WriteFailed::NotOpened) => return false,
        };
        result.is_ok()
    }

    /// After a paste, give the user's copy back once the app has read the
    /// transcript. Without one the transcript stays, unless the dictation
    /// was cancelled or the final clipboard write failed.
    fn finish(self, target: &target::Target, pasted: bool, restore_now: bool) {
        if !pasted {
            input_activity::stop();
        }
        let Some(saved) = self.saved else { return };
        if pasted {
            saved.restore_after(paste::restore_delay(target), self.sequence);
        } else if restore_now {
            saved.restore_now(self.sequence);
        }
    }
}

impl Controller {
    /// Put `text` on the clipboard, keeping the user's own copy if Settings
    /// asks for it back.
    fn write_clipboard(&self, text: &str) -> Option<OnClipboard> {
        let (restore, fits) = self.stores.settings.read(|s| (s.voice_dictation.restore_clipboard, s.voice_dictation.fits_to_cursor));
        let saved = if restore { paste::SavedClipboard::take() } else { None };
        match paste::try_write_clipboard_text(text) {
            Ok(sequence) => {
                if fits {
                    input_activity::watch();
                }
                Some(OnClipboard { saved, sequence })
            }
            Err(failed) => {
                if let Some(saved) = saved {
                    saved.restore_after_failed_write(failed);
                }
                None
            }
        }
    }

    pub(super) fn deliver(self: &Arc<Self>, cfg: &SessionConfig, result: SegmentResult, samples: &[f32], mut metrics: Metrics, stopped: Instant, rms: f32) {
        if !self.is_current(cfg.generation) {
            return;
        }
        let (raw, text) = (result.raw.clone(), result.text.clone());
        let options = DeliveryOptions {
            spoken_enter: cfg.spoken_enter,
            around: cfg.target.surroundings.as_ref(),
            protected: &cfg.protected,
        };
        let delivery = match prepare(&raw, &text, cfg.recipe.context, rms, &options) {
            Ok(d) => d,
            Err(e) => return self.fail_session(cfg.generation, e),
        };
        if !self.is_current(cfg.generation) {
            return;
        }
        let still_current = || self.is_current(cfg.generation);

        // Only "press enter" was said: press it and deliver no text.
        if delivery.text.is_empty() {
            let pressed = paste::focus(&cfg.target).is_some_and(|front| paste::press_enter(front, still_current));
            if pressed {
                if let Some(last) = self.last_paste.lock().as_mut() {
                    last.pasted = false;
                }
            }
            self.outcome(
                Some(cfg.generation),
                DictationView {
                    phase: Phase::Completed,
                    outcome: Some(if pressed { "Enter pressed" } else { "Nothing to paste" }.into()),
                    context: cfg.recipe.context,
                    ..Default::default()
                },
            );
            return;
        }

        // The clipboard is authoritative: write it first.
        let text = delivery.text.trim().to_string();
        *self.last_paste.lock() = Some(LastPaste::delivered(text.clone(), cfg.target.clone()));
        let Some(mut clipboard) = self.write_clipboard(&delivery.text) else {
            return self.fail_session(cfg.generation, DictationError::ClipboardFailed);
        };
        metrics.stop_to_clipboard_ms = stopped.elapsed().as_millis() as u64;
        let chunks = if cfg.recipe.context == AppContext::Terminal && cfg.splits_terminal_pastes {
            paste_chunks(&delivery.text)
        } else {
            vec![delivery.text.clone()]
        };
        // Checked again right before each keystroke: Esc can land while the
        // paste waits for the app or the shortcut's keys.
        let input_at_paste = Cell::new(None);
        let before_keys = || {
            input_at_paste.set(input_activity::count());
            still_current()
        };
        let mut copied = true;
        let front = if chunks.len() > 1 {
            let sent = paste_in_pieces(&cfg.target, &chunks, before_keys, |chunk| {
                clipboard.track_write(paste::try_write_clipboard_text(chunk))
            });
            // Leave the whole text on the clipboard, not the last piece.
            if still_current() {
                copied = clipboard.track_write(paste::try_write_clipboard_text(&delivery.text));
            }
            sent
        } else {
            paste::paste(&cfg.target, before_keys)
        };
        let pasted = front.is_some();
        let entered = front.filter(|_| delivery.press_enter).is_some_and(|front| {
            std::thread::sleep(Duration::from_millis(120));
            paste::press_enter(front, still_current)
        });
        let release_to_paste = stopped.elapsed();
        if pasted {
            if let Some(last) = self.last_paste.lock().as_mut() {
                last.sent(input_at_paste.get(), entered);
            }
        }
        clipboard.finish(&cfg.target, pasted, !copied || !still_current());

        let outcome = match (pasted, entered) {
            (false, _) if !copied => return self.fail_session(cfg.generation, DictationError::ClipboardFailed),
            (true, _) if !copied => "Pasted, clipboard update failed",
            (true, true) => "Pasted and sent",
            (true, false) => "Paste sent",
            _ => "Copied only",
        };
        let shown = self.outcome(
            Some(cfg.generation),
            DictationView {
                phase: Phase::Completed,
                outcome: Some(outcome.into()),
                error_title: None,
                error_detail: None,
                context: cfg.recipe.context,
            },
        );
        if !shown {
            // Cancelled during delivery: nothing is recorded or learned.
            return;
        }
        self.record(cfg, std::slice::from_ref(&result), &raw, &text, samples, metrics, release_to_paste, pasted);
        self.shell.state_changed();
    }

    /// Paste the last transcript again, into the app it went to.
    pub fn paste_last(self: &Arc<Self>) {
        let Some(last) = self.last_paste.lock().clone() else { return };
        let me = self.clone();
        std::thread::spawn(move || {
            let Some(clipboard) = me.write_clipboard(&last.text) else { return };
            let input_at_paste = Cell::new(None);
            let pasted = paste::paste(&last.target, || {
                input_at_paste.set(input_activity::count());
                true
            })
            .is_some();
            clipboard.finish(&last.target, pasted, false);
            if !pasted {
                return;
            }
            if let Some(current) = me.last_paste.lock().as_mut().filter(|c| c.at == last.at) {
                current.sent(input_at_paste.get(), false);
            }
        });
    }
}

pub(super) fn paste_in_pieces(
    target: &target::Target,
    chunks: &[String],
    still_current: impl Fn() -> bool,
    mut write: impl FnMut(&str) -> bool,
) -> Option<paste::Front> {
    let mut front = None;
    for (i, chunk) in chunks.iter().enumerate() {
        if i > 0 {
            // Let the app read the clipboard before it changes.
            std::thread::sleep(Duration::from_millis(150));
        }
        if !still_current() || !write(chunk) {
            return None;
        }
        front = Some(paste::paste(target, &still_current)?);
    }
    front
}

#[test]
fn split_paste_tracks_last_owned_sequence_even_on_failure() {
    let mut clipboard = OnClipboard { saved: None, sequence: 1 };
    assert!(clipboard.track_write(Ok(2)));
    assert_eq!(clipboard.sequence, 2);
    assert!(!clipboard.track_write(Err(paste::WriteFailed::NotOpened)));
    assert_eq!(clipboard.sequence, 2);
    assert!(!clipboard.track_write(Err(paste::WriteFailed::Emptied { sequence: 3 })));
    assert_eq!(clipboard.sequence, 3);
}
