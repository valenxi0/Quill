//! The live half of a Sketch: ink over the monitor under the pointer, a bar
//! with the controls, and a screenshot per group of marks, per click and per
//! settled screen change. The idea and its interaction come from Scrawl by
//! Kit Langton (github.com/kitlangton/scrawl, MIT), by way of Nano.
//!
//! Hold the draw key and move the pointer to draw, or turn on Draw and drag.
//! Clicks and scrolls otherwise pass through to the app underneath. A click,
//! a scroll or an app switch means the screen may have changed, so the next
//! mark starts a new screenshot.

use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use quill_core::speech::SAMPLE_RATE;
use quill_core::settings::{SketchCapture, SketchSettings};
use quill_core::sketch::{
    clock, steady, stroke_length, ChangeWatcher, Image, Moment, MomentKind, Place, Point, Stroke, MAXIMUM_FRAMES,
    MINIMUM_STROKE_LENGTH,
};
use serde::Serialize;

use crate::overlay;
use crate::platform::mouse::{MouseEvent, MouseHook};
use crate::platform::screen::{self, Monitor};
use crate::shell::Shell;

/// What the Sketch bar shows.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SketchView {
    pub marks: usize,
    pub frame_limit: Option<usize>,
    pub pen_on: bool,
    pub draw_key: String,
    pub finish_shortcut: String,
    /// Unix milliseconds, for the bar's clock.
    pub started_at: i64,
}

/// The bar's size in logical pixels.
pub const BAR_WIDTH: f64 = 560.0;
pub const BAR_HEIGHT: f64 = 52.0;

/// Where the bar starts on `m`, in physical pixels (left, top, right, bottom):
/// centred, above the dictation pill. The user can drag it elsewhere.
pub fn bar_rect(m: &Monitor) -> (i32, i32, i32, i32) {
    let s = m.scale as f64;
    let (wl, _, wr, wb) = m.work;
    let w = (BAR_WIDTH * s) as i32;
    let h = (BAR_HEIGHT * s) as i32;
    let left = wl + (wr - wl - w) / 2;
    let bottom = wb - ((overlay::MARGIN + overlay::HEIGHT + 4.0) * s) as i32;
    (left, bottom - h, left + w, bottom)
}

struct Frame {
    image: Option<Arc<Image>>,
    strokes: Vec<Stroke>,
    place: Place,
    /// Bumped by each retake, so an older capture never lands after a newer one.
    shots: u64,
}

// Reserve a slot for each marked screen, including captures still in flight.
// A single monitor image is the minimum working set.
fn capacity(width: usize, height: usize) -> usize {
    const BYTES: usize = 384 * 1024 * 1024;
    (BYTES / (width * height * 4).max(1)).clamp(1, 32)
}

#[derive(Default)]
struct Inner {
    frames: Vec<Frame>,
    drawing: Vec<Point>,
    /// Where the pointer really is; the ink trails it a little.
    pointer: Point,
    drawing_start: usize,
    sent: usize,
    screen_changed: bool,
    pen_on: bool,
    pen_down: bool,
    candidates: Vec<Moment>,
    slots: usize,
    next_shot: u64,
    start_place: Place,
}

impl Inner {
    /// Called after adding one screen. Prefer recent clicks over automatic
    /// captures. Never evict ink.
    fn trim(&mut self) -> Option<usize> {
        if self.frames.len() + self.candidates.len() <= self.slots {
            return None;
        }
        let (index, _) = self.candidates.iter().enumerate().min_by_key(|(_, m)| m.kind)?;
        self.candidates.remove(index);
        Some(index)
    }

    fn retain(&mut self, moment: Moment) -> bool {
        let i = self.candidates.partition_point(|m| m.sample <= moment.sample);
        // Only merge consecutive events of the same kind. A mark in between
        // may need both screens for the transcript.
        if i > 0 {
            let previous = &self.candidates[i - 1];
            if previous.kind == moment.kind
                && !self.frames.iter().flat_map(|f| &f.strokes).any(|s| (previous.sample..=moment.sample).contains(&s.start_sample))
                && quill_core::sketch::same_screen(&previous.image, &moment.image)
            {
                return false;
            }
        }
        self.candidates.insert(i, moment);
        self.trim() != Some(i)
    }

    fn limit(&self) -> Option<usize> {
        let limit = self.slots.min(MAXIMUM_FRAMES);
        (self.frames.len() >= limit && self.screen_changed).then_some(limit)
    }

    fn mark(&mut self, stroke: Stroke) -> Option<(usize, u64)> {
        if self.limit().is_some() {
            return None;
        }
        if self.screen_changed || self.frames.is_empty() {
            self.frames.push(Frame { image: None, strokes: Vec::new(), place: Place::default(), shots: 0 });
            self.screen_changed = false;
            let _ = self.trim();
        }
        self.next_shot += 1;
        let index = self.frames.len() - 1;
        let frame = &mut self.frames[index];
        frame.strokes.push(stroke);
        frame.shots = self.next_shot;
        Some((index, frame.shots))
    }
}

pub struct Session {
    shell: Arc<dyn Shell>,
    pub monitor: Monitor,
    pub settings: SketchSettings,
    capture_lock: Arc<Mutex<()>>,
    clock: Box<dyn Fn() -> usize + Send + Sync>,
    started: Instant,
    start_sample: usize,
    view: Mutex<SketchView>,
    inner: Arc<Mutex<Inner>>,
    hook: Mutex<Option<MouseHook>>,
    stopped: AtomicBool,
    threads: Mutex<Vec<std::thread::JoinHandle<()>>>,
}

/// Everything worth considering for the screenshots.
pub struct Capture {
    pub moments: Vec<Moment>,
    pub missing_marks: bool,
    pub monitor: Monitor,
}

impl Session {
    /// Starts watching the mouse and the screen. `clock` is the recording's sample count.
    pub fn start(
        shell: Arc<dyn Shell>,
        monitor: Monitor,
        settings: SketchSettings,
        clock: impl Fn() -> usize + Send + Sync + 'static,
    ) -> anyhow::Result<Arc<Session>> {
        let start_sample = clock();
        let view = SketchView {
            marks: 0,
            frame_limit: None,
            pen_on: false,
            draw_key: settings.draw_key.name().into(),
            finish_shortcut: settings.hotkey.display(),
            started_at: chrono::Utc::now().timestamp_millis(),
        };
        let session = Arc::new(Session {
            shell,
            monitor,
            settings,
            capture_lock: Arc::new(Mutex::new(())),
            clock: Box::new(clock),
            started: Instant::now(),
            start_sample,
            view: Mutex::new(view),
            inner: Arc::new(Mutex::new(Inner {
                screen_changed: true, start_place: screen::front_place(),
                slots: capacity(monitor.width as usize, monitor.height as usize),
                ..Default::default()
            })),
            hook: Mutex::new(None),
            stopped: AtomicBool::new(false),
            threads: Mutex::new(Vec::new()),
        });

        let (tx, rx) = channel();
        *session.hook.lock() = Some(MouseHook::install(session.settings.draw_key.modifier(), tx)?);
        let me = session.clone();
        // The live stroke goes out once a frame, not once per mouse event:
        // a 1000 Hz mouse would otherwise flood the ink window.
        let input = std::thread::Builder::new().name("quill-sketch-input".into()).spawn(move || {
            const FRAME: Duration = Duration::from_millis(8);
            let mut flushed = Instant::now();
            while !me.stopped.load(SeqCst) {
                match rx.recv_timeout(FRAME.saturating_sub(flushed.elapsed())) {
                    Ok(event) => me.handle(event),
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }
                if flushed.elapsed() >= FRAME {
                    me.flush_live();
                    flushed = Instant::now();
                }
            }
        })?;
        let me = session.clone();
        let watcher = std::thread::Builder::new().name("quill-sketch-watch".into()).spawn(move || me.watch()).inspect_err(|_| session.stop())?;
        session.threads.lock().extend([input, watcher]);
        if session.settings.capture == SketchCapture::Automatic {
            let me = session.clone();
            let first = std::thread::spawn(move || {
                std::thread::park_timeout(Duration::from_millis(600));
                if !me.stopped.load(SeqCst) {
                    me.capture_candidate(MomentKind::Start, me.start_sample, None);
                }
            });
            session.threads.lock().push(first);
        }
        Ok(session)
    }

    pub fn show(&self) {
        if self.stopped.load(SeqCst) {
            return;
        }
        self.shell.sketch_show(&self.monitor, &self.view());
        // Window creation can race a stop. Startup still excludes a new session.
        if self.stopped.load(SeqCst) {
            self.shell.sketch_hide();
        }
    }

    pub fn view(&self) -> SketchView {
        self.view.lock().clone()
    }

    fn publish(&self) {
        let (marks, pen_on, limit) = {
            let inner = self.inner.lock();
            (inner.frames.iter().map(|f| f.strokes.len()).sum(), inner.pen_on, inner.limit())
        };
        let view = {
            let mut v = self.view.lock();
            v.marks = marks;
            v.frame_limit = limit;
            v.pen_on = pen_on;
            v.clone()
        };
        // A click just as the Sketch ends must not start the hidden bar again.
        if !self.stopped.load(SeqCst) {
            self.shell.sketch_view(&view);
        }
    }

    pub fn toggle_pen(&self) {
        let on = {
            let mut inner = self.inner.lock();
            inner.pen_on = !inner.pen_on;
            inner.pen_down = false;
            inner.pen_on
        };
        self.end_drawing();
        self.shell.sketch_pen(on);
        self.publish();
    }

    /// Removes the most recent mark.
    pub fn undo(&self) {
        {
            let mut inner = self.inner.lock();
            let Some(i) = inner.frames.iter().rposition(|f| !f.strokes.is_empty()) else { return };
            inner.frames[i].strokes.pop();
            if inner.frames[i].strokes.is_empty() {
                inner.frames.remove(i);
                inner.screen_changed = true;
            }
        }
        self.shell.sketch_undo();
        self.publish();
    }

    fn seconds(&self, sample: usize) -> f64 {
        sample.saturating_sub(self.start_sample) as f64 / SAMPLE_RATE as f64
    }

    /// Monitor-relative physical pixels to the ink window's CSS pixels.
    fn css(&self, points: &[Point]) -> Vec<(f32, f32)> {
        points.iter().map(|p| (p.x / self.monitor.scale, p.y / self.monitor.scale)).collect()
    }

    fn local(&self, x: i32, y: i32) -> Point {
        Point { x: (x - self.monitor.left) as f32, y: (y - self.monitor.top) as f32 }
    }

    fn over_bar(&self, x: i32, y: i32) -> bool {
        let (l, t, r, b) = self.shell.sketch_bar_rect().unwrap_or_else(|| bar_rect(&self.monitor));
        x >= l && x < r && y >= t && y < b
    }

    fn changed(&self) {
        let warn = {
            let mut inner = self.inner.lock();
            let new = !inner.screen_changed;
            inner.screen_changed = true;
            new && inner.limit().is_some()
        };
        if warn {
            self.publish();
        }
    }

    fn handle(self: &Arc<Self>, event: MouseEvent) {
        if self.stopped.load(SeqCst) {
            return;
        }
        let (pen_on, pen_down, drawing) = {
            let i = self.inner.lock();
            (i.pen_on, i.pen_down, !i.drawing.is_empty())
        };
        match event {
            MouseEvent::Move { x, y, draw } => {
                if pen_on {
                    if pen_down {
                        self.add(x, y);
                    }
                } else if !draw || !self.monitor.contains(x, y) {
                    if drawing {
                        self.end_drawing();
                    }
                } else {
                    self.add(x, y);
                }
            }
            MouseEvent::LeftDown { x, y } => {
                // A click on the bar doesn't change what is being marked.
                if self.over_bar(x, y) {
                    return;
                }
                if pen_on {
                    if self.monitor.contains(x, y) {
                        self.end_drawing();
                        self.inner.lock().pen_down = true;
                        self.add(x, y);
                    }
                    return;
                }
                self.changed();
                if self.settings.capture != SketchCapture::Marks && self.monitor.contains(x, y) {
                    self.click(x, y);
                }
            }
            MouseEvent::LeftUp { x, y } => {
                if pen_on && pen_down {
                    self.add(x, y);
                    self.inner.lock().pen_down = false;
                    self.end_drawing();
                }
            }
            MouseEvent::Other => {
                if !pen_on {
                    self.changed();
                }
            }
        }
    }

    fn add(&self, x: i32, y: i32) {
        let raw = self.local(x, y);
        let mut inner = self.inner.lock();
        if inner.limit().is_some() {
            return;
        }
        let point = match inner.drawing.last() {
            None => {
                inner.drawing_start = (self.clock)();
                raw
            }
            Some(&last) => {
                if (inner.pointer.x - raw.x).hypot(inner.pointer.y - raw.y) < 0.75 {
                    return;
                }
                steady(last, raw)
            }
        };
        inner.pointer = raw;
        inner.drawing.push(point);
    }

    fn flush_live(&self) {
        let points = {
            let mut inner = self.inner.lock();
            if self.stopped.load(SeqCst) || inner.sent >= inner.drawing.len() {
                return;
            }
            let points = self.css(&inner.drawing[inner.sent..]);
            inner.sent = inner.drawing.len();
            points
        };
        self.shell.sketch_live(&points);
    }

    fn end_drawing(&self) {
        let (points, start) = {
            let mut inner = self.inner.lock();
            inner.sent = 0;
            // The stroke ends where the pointer is, not where the ink trailed to.
            let pointer = inner.pointer;
            if inner.drawing.last().is_some_and(|&last| last != pointer) {
                inner.drawing.push(pointer);
            }
            (std::mem::take(&mut inner.drawing), inner.drawing_start)
        };
        self.shell.sketch_live(&[]);
        if stroke_length(&points) < MINIMUM_STROKE_LENGTH {
            return;
        }
        let middle = points[points.len() / 2];
        let css = self.css(&points);
        let result = self.inner.lock().mark(Stroke { points, start_sample: start });
        let Some((index, shots)) = result else {
            self.publish();
            return;
        };
        self.shell.sketch_commit(&css, &clock(self.seconds(start)));
        self.publish();
        // Each new mark retakes its group's screenshot, so the image is the
        // screen as it looked when the last of those marks was drawn.
        let monitor = self.monitor;
        let (mx, my) = (monitor.left + middle.x as i32, monitor.top + middle.y as i32);
        let shot = std::thread::spawn({
            let inner = self.inner.clone();
            let gate = self.capture_lock.clone();
            move || {
                let _guard = gate.lock();
                let need_place = {
                    let inner = inner.lock();
                    let Some(frame) = inner.frames.get(index).filter(|f| f.shots == shots) else { return };
                    frame.place.app.is_none()
                };
                let image = screen::capture(&monitor).map(Arc::new);
                let place = need_place.then(|| screen::window_at(mx, my));
                let mut inner = inner.lock();
                if let Some(frame) = inner.frames.get_mut(index).filter(|f| f.shots == shots) {
                    if let Some(place) = place {
                        frame.place = place;
                    }
                    if image.is_some() {
                        frame.image = image;
                    }
                }
            }
        });
        self.track(shot);
    }

    /// What was clicked, as it looked at the click.
    fn click(self: &Arc<Self>, x: i32, y: i32) {
        let sample = (self.clock)();
        let me = self.clone();
        let shot = std::thread::spawn(move || me.capture_candidate(MomentKind::Click, sample, Some((x, y))));
        self.track(shot);
    }

    fn capture_candidate(&self, kind: MomentKind, sample: usize, click: Option<(i32, i32)>) {
        // Skip optional captures under load instead of queuing stale screens.
        let Some(guard) = self.capture_lock.try_lock() else { return };
        if self.stopped.load(SeqCst) {
            return;
        }
        let Some(image) = screen::capture(&self.monitor) else { return };
        let place = match click {
            Some((x, y)) => screen::window_at(x, y),
            None if kind == MomentKind::Start => self.inner.lock().start_place.clone(),
            None => screen::front_place(),
        };
        let kept = self.inner.lock().retain(Moment {
            kind, sample, image: Arc::new(image), place,
            click: click.map(|(x, y)| self.local(x, y)), strokes: vec![],
        });
        drop(guard);
        // UI Automation can take 150 ms. Let the next capture proceed and
        // only describe a click that survived preliminary filtering.
        if let (true, Some((x, y))) = (kept, click) {
            let element = screen::element_at(x, y);
            let mut inner = self.inner.lock();
            if let Some(m) = inner.candidates.iter_mut().find(|m| m.kind == kind && m.sample == sample && m.click == Some(self.local(x, y))) {
                m.place.element = element;
            }
        }
    }

    /// Five times a second: has the screen changed and settled, or has
    /// another app come forward?
    fn watch(&self) {
        let mut watcher = ChangeWatcher::new();
        let mut front = unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() }.0 as isize;
        while !self.stopped.load(SeqCst) {
            std::thread::park_timeout(Duration::from_millis(200));
            if self.stopped.load(SeqCst) {
                break;
            }
            let now = self.started.elapsed().as_secs_f64();
            let fg = unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() }.0 as isize;
            if fg != front {
                front = fg;
                self.changed();
            }
            if let Some(grid) = screen::grid(&self.monitor) {
                watcher.feed(grid, now);
            }
            if let Some(start) = watcher.settled(now) {
                self.changed();
                if self.settings.capture == SketchCapture::Automatic {
                    let sample = self.start_sample + (start * SAMPLE_RATE as f64) as usize;
                    self.capture_candidate(MomentKind::Change, sample, None);
                }
            }
        }
    }

    fn stop(&self) {
        if self.stop_input() {
            self.shell.sketch_hide();
        }
    }

    fn stop_input(&self) -> bool {
        if self.stopped.swap(true, SeqCst) {
            return false;
        }
        // Dropping the hook closes the input channel.
        self.hook.lock().take();
        for thread in self.threads.lock().iter() {
            thread.thread().unpark();
        }
        true
    }

    fn track(&self, shot: std::thread::JoinHandle<()>) {
        let mut threads = self.threads.lock();
        threads.retain(|t| !t.is_finished());
        threads.push(shot);
    }

    fn join(&self) {
        loop {
            let threads: Vec<_> = std::mem::take(&mut *self.threads.lock());
            if threads.is_empty() {
                return;
            }
            for t in threads {
                let _ = t.join();
            }
        }
    }

    /// Predict the final cuts using the same selection rules. Only timestamps
    /// are needed, so share the images and leave stroke coordinates behind.
    pub fn provisional_marks(&self) -> Vec<(usize, usize)> {
        let mut moments = {
            let inner = self.inner.lock();
            let mut moments = inner.candidates.clone();
            for frame in &inner.frames {
                let Some(image) = &frame.image else { continue };
                let strokes = frame.strokes.iter().map(|s| Stroke {
                    points: Vec::new(), start_sample: s.start_sample,
                }).collect();
                moments.push(Moment {
                    kind: MomentKind::Marks, sample: frame.strokes[0].start_sample,
                    image: image.clone(), strokes, click: None, place: Place::default(),
                });
            }
            moments
        };
        moments = quill_core::sketch::pick(moments, self.started.elapsed().as_secs_f64());
        quill_core::sketch::anchors(&moments).into_iter().enumerate().map(|(i, a)| (i, a.sample)).collect()
    }

    /// Stop input immediately, even if the speech worker is still busy.
    pub fn freeze(&self) -> Option<Arc<Image>> {
        if !self.stop_input() {
            return None;
        }
        self.end_drawing();
        let fallback = {
            let inner = self.inner.lock();
            inner.frames.iter().any(|f| f.image.is_none())
                || (self.settings.capture == SketchCapture::Automatic && inner.frames.is_empty() && inner.candidates.is_empty())
        };
        // Keep the pill excluded from capture through the last screenshot.
        let now = fallback.then(|| screen::capture(&self.monitor)).flatten().map(Arc::new);
        self.shell.sketch_hide();
        now
    }

    pub fn finish(&self, now: Option<Arc<Image>>) -> Capture {
        self.join();
        let mut inner = self.inner.lock();
        let mut moments = std::mem::take(&mut inner.candidates);
        let mut missing_marks = false;
        for frame in inner.frames.drain(..) {
            if frame.strokes.is_empty() {
                continue;
            }
            let image = match frame.image {
                Some(i) => Some(i),
                None => now.clone(),
            };
            let Some(image) = image else {
                missing_marks = true;
                continue;
            };
            let sample = frame.strokes.iter().map(|s| s.start_sample).min().unwrap_or(0);
            moments.push(Moment { kind: MomentKind::Marks, sample, image, strokes: frame.strokes, click: None, place: frame.place });
        }
        if moments.is_empty() && self.settings.capture == SketchCapture::Automatic {
            if let Some(image) = now.clone() {
                moments.push(Moment {
                    kind: MomentKind::Start,
                    sample: self.start_sample,
                    image,
                    strokes: vec![],
                    click: None,
                    place: inner.start_place.clone(),
                });
            }
        }
        Capture { moments, missing_marks, monitor: self.monitor }
    }

    pub fn cancel(&self) {
        self.stop();
        let mut inner = self.inner.lock();
        inner.frames.clear();
        inner.candidates.clear();
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(kind: MomentKind, sample: usize, shade: u8) -> Moment {
        Moment {
            kind, sample, strokes: vec![], place: Place::default(), click: None,
            image: Arc::new(Image { width: 4, height: 4, rgba: vec![shade; 64] }),
        }
    }

    fn stroke(start_sample: usize) -> Stroke {
        Stroke { start_sample, points: vec![Point::default()] }
    }

    #[test]
    fn sketch_budget_reserves_ink_and_drops_duplicate_clicks() {
        assert_eq!(capacity(3840, 2160), 12);
        let mut inner = Inner { slots: 2, ..Default::default() };
        inner.retain(event(MomentKind::Start, 0, 10));
        inner.retain(event(MomentKind::Click, 10, 60));
        inner.retain(event(MomentKind::Click, 20, 60));
        assert_eq!(inner.candidates[1].sample, 10);
        inner.mark(stroke(30)).unwrap();
        assert_eq!(inner.candidates.len(), 1);
        assert_eq!(inner.candidates[0].kind, MomentKind::Click);
        inner.retain(event(MomentKind::Change, 40, 90));
        assert_eq!(inner.candidates[0].sample, 10);
        inner.screen_changed = true;
        inner.mark(stroke(50)).unwrap();
        assert!(inner.candidates.is_empty());
        assert_eq!(inner.frames.len(), 2);
    }

    #[test]
    fn sketch_never_reuses_a_full_group_for_a_different_screen() {
        let mut inner = Inner { slots: 12, ..Default::default() };
        for i in 0..MAXIMUM_FRAMES {
            inner.screen_changed = true;
            assert_eq!(inner.mark(stroke(i)).unwrap().0, i);
        }
        let (_, last) = inner.mark(stroke(40)).unwrap();
        inner.screen_changed = true;
        assert_eq!(inner.limit(), Some(MAXIMUM_FRAMES));
        assert!(inner.mark(stroke(50)).is_none());
        assert_eq!(inner.frames.last().unwrap().shots, last);
        inner.frames.pop();
        let (_, next) = inner.mark(stroke(60)).unwrap();
        assert!(next > last, "an undone shot cannot replace a new one");
    }
}
