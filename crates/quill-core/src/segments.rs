//! Early segments for long dictations, and the pause-aware splitter
//! (section 4.4). All sample counts are at 16 kHz mono.

use std::ops::Range;

use crate::speech::{has_speech, rms, SpeechMap, SAMPLE_RATE};

/// Uncommitted audio needed before looking for a cut.
pub const EARLY_MIN_SECONDS: f32 = 8.0;
/// How far back from the end to look for a pause.
pub const PAUSE_SEARCH_SECONDS: f32 = 5.0;
/// The most audio heard again for context. More of it reads the same and adds
/// to the wait after release; with 5 s, words start going missing. Reaching
/// back over several pieces (16 or 24 s) gets a few names right and loses
/// whole sentences.
pub const CONTEXT_SECONDS: f32 = 8.0;
/// The same for the last piece, the only one the speaker waits for.
pub const LAST_CONTEXT_SECONDS: f32 = 2.0;
const WINDOW: usize = SAMPLE_RATE * 400 / 1000;
const HOP: usize = SAMPLE_RATE / 10;
const QUIET_RMS: f32 = 0.012;
const QUIET_RELATIVE: f32 = 0.15;

/// Centre of the quietest 400 ms window in `samples`, scanned with a 100 ms
/// hop, if it is quiet enough to be a pause: RMS under 0.012, or under 15 % of
/// the stretch's overall RMS. The returned index is relative to `samples`.
pub fn find_pause(samples: &[f32]) -> Option<usize> {
    if samples.len() < WINDOW {
        return None;
    }
    let overall = rms(samples);
    let mut best: Option<(usize, f32)> = None;
    let mut start = 0;
    while start + WINDOW <= samples.len() {
        let r = rms(&samples[start..start + WINDOW]);
        if best.map_or(true, |(_, b)| r < b) {
            best = Some((start, r));
        }
        start += HOP;
    }
    let (start, r) = best?;
    (r < QUIET_RMS || r < overall * QUIET_RELATIVE).then_some(start + WINDOW / 2)
}

/// A stretch to recognize: `start..end` is new, and the audio from `from` to
/// `start` was already recognized, and is heard again for its context.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Piece {
    pub from: usize,
    pub start: usize,
    pub end: usize,
}

/// Decides where to cut committed pieces off a growing recording.
#[derive(Debug, Clone)]
pub struct EarlySegmenter {
    committed: usize,
    /// Start of the piece just before the committed point, if it had speech.
    previous: Option<usize>,
    min_seconds: f32,
    search_seconds: f32,
    context_seconds: f32,
    last_context_seconds: f32,
}

impl Default for EarlySegmenter {
    fn default() -> Self {
        Self::with_windows(EARLY_MIN_SECONDS, PAUSE_SEARCH_SECONDS, CONTEXT_SECONDS, LAST_CONTEXT_SECONDS)
    }
}

impl EarlySegmenter {
    pub fn with_windows(min_seconds: f32, search_seconds: f32, context_seconds: f32, last_context_seconds: f32) -> Self {
        Self { committed: 0, previous: None, min_seconds, search_seconds, context_seconds, last_context_seconds }
    }

    pub fn committed(&self) -> usize {
        self.committed
    }

    /// Called about once a second with the whole recording so far. Returns
    /// the sample range of a newly committed piece, if there is one.
    pub fn poll(&mut self, samples: &[f32]) -> Option<Range<usize>> {
        let pending = samples.len().saturating_sub(self.committed);
        if (pending as f32) < self.min_seconds * SAMPLE_RATE as f32 {
            return None;
        }
        let search = (self.search_seconds * SAMPLE_RATE as f32) as usize;
        let from = samples.len() - search.min(pending);
        let cut = from + find_pause(&samples[from..])?;
        let range = self.committed..cut;
        self.committed = cut;
        Some(range)
    }

    /// `range` with the piece before it as context. Every range from `poll`
    /// and `last_piece` goes through here in order; one without speech is not
    /// recognized, and what follows it starts afresh.
    pub fn with_context(&mut self, range: Range<usize>, has_speech: bool) -> Option<Piece> {
        self.piece(range, has_speech, self.context_seconds)
    }

    /// `with_context` for the range from `last_piece`.
    pub fn last_with_context(&mut self, range: Range<usize>) -> Option<Piece> {
        self.piece(range, true, self.last_context_seconds)
    }

    fn piece(&mut self, range: Range<usize>, has_speech: bool, context_seconds: f32) -> Option<Piece> {
        let most = (context_seconds * SAMPLE_RATE as f32) as usize;
        let from = self.previous.take().map_or(range.start, |p| p.max(range.start.saturating_sub(most)));
        if !has_speech {
            return None;
        }
        self.previous = Some(range.start);
        Some(Piece { from, start: range.start, end: range.end })
    }

    /// The uncommitted tail left at release.
    pub fn tail<'a>(&self, samples: &'a [f32]) -> &'a [f32] {
        &samples[self.committed.min(samples.len())..]
    }

    /// The part of the tail to recognize at release. The speech map trims
    /// silence at both ends; without it, a quiet tail after early segments
    /// is dropped. With no early segments there is always something.
    pub fn last_piece(&self, samples: &[f32], speech: Option<&SpeechMap>) -> Option<Range<usize>> {
        let tail = self.tail(samples);
        let range = samples.len() - tail.len()..samples.len();
        let piece = match speech {
            Some(map) => map.crop(&range),
            None => has_speech(tail).then(|| range.clone()),
        };
        piece.or_else(|| (self.committed == 0).then_some(range))
    }
}

/// Split into pieces of at most `max_seconds`, cutting each at a pause in its
/// last third, or hard-cutting at the maximum.
pub fn split(samples: &[f32], max_seconds: f32) -> Vec<Range<usize>> {
    let max = (max_seconds * SAMPLE_RATE as f32) as usize;
    let mut out = Vec::new();
    let mut start = 0;
    while samples.len() - start > max {
        let end = start + max;
        let third = start + max * 2 / 3;
        let cut = find_pause(&samples[third..end]).map_or(end, |p| third + p);
        out.push(start..cut);
        start = cut;
    }
    if start < samples.len() {
        out.push(start..samples.len());
    }
    out
}

/// Pad with trailing silence up to `min_seconds`.
pub fn pad(samples: &[f32], min_seconds: f32) -> Vec<f32> {
    let min = (min_seconds * SAMPLE_RATE as f32).ceil() as usize;
    let mut out = samples.to_vec();
    if out.len() < min {
        out.resize(min, 0.0);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(seconds: f32, amp: f32) -> Vec<f32> {
        let n = (seconds * SAMPLE_RATE as f32) as usize;
        (0..n).map(|i| amp * ((i as f32) * 0.07).sin()).collect()
    }

    fn silence(seconds: f32) -> Vec<f32> {
        vec![0.0; (seconds * SAMPLE_RATE as f32) as usize]
    }

    #[test]
    fn pause_finder() {
        let mut s = tone(2.0, 0.3);
        s.extend(silence(0.6));
        s.extend(tone(2.0, 0.3));
        let p = find_pause(&s).unwrap();
        let (lo, hi) = (2 * SAMPLE_RATE, (2.6 * SAMPLE_RATE as f32) as usize);
        assert!(p > lo && p < hi, "pause at {p}");
        assert_eq!(find_pause(&tone(4.0, 0.3)), None, "no pause in steady speech");
        assert_eq!(find_pause(&silence(0.2)), None, "too short to judge");
    }

    #[test]
    fn early_segments_wait_for_eight_seconds_and_a_pause() {
        let mut seg = EarlySegmenter::default();
        let mut s = tone(4.0, 0.3);
        assert_eq!(seg.poll(&s), None);
        s.extend(silence(0.5));
        s.extend(tone(3.4, 0.3));
        assert_eq!(seg.poll(&s), None, "still under 8 s");
        s.extend(tone(0.2, 0.3));
        let r = seg.poll(&s).expect("cut at the pause");
        assert_eq!(r.start, 0);
        assert!(r.end > 4 * SAMPLE_RATE && r.end < (4.5 * SAMPLE_RATE as f32) as usize);
        assert_eq!(seg.tail(&s).len(), s.len() - r.end);
        // Without a pause, nothing is cut, however long it gets.
        let mut seg = EarlySegmenter::default();
        assert_eq!(seg.poll(&tone(20.0, 0.3)), None);
    }

    #[test]
    fn a_piece_is_heard_with_the_one_before_it() {
        let mut seg = EarlySegmenter::default();
        assert_eq!(seg.with_context(0..100, true), Some(Piece { from: 0, start: 0, end: 100 }));
        assert_eq!(seg.with_context(100..180, true), Some(Piece { from: 0, start: 100, end: 180 }));
        assert_eq!(seg.with_context(180..300, true), Some(Piece { from: 100, start: 180, end: 300 }));
        assert_eq!(seg.with_context(300..400, false), None);
        assert_eq!(seg.with_context(400..500, true), Some(Piece { from: 400, start: 400, end: 500 }), "nothing said just before");
        let (long, end) = (60 * SAMPLE_RATE, 65 * SAMPLE_RATE);
        assert!(seg.with_context(500..long, true).is_some());
        assert_eq!(seg.with_context(long..end, true), Some(Piece { from: 52 * SAMPLE_RATE, start: long, end }), "8 s is plenty");
        assert_eq!(seg.last_with_context(end..end + 9), Some(Piece { from: 63 * SAMPLE_RATE, start: end, end: end + 9 }), "and less at release");
    }

    #[test]
    fn last_piece_is_trimmed_and_only_dropped_after_early_segments() {
        let quiet = silence(3.0);
        let mut speech = SpeechMap::default();
        let fresh = EarlySegmenter::default();
        assert_eq!(fresh.last_piece(&quiet, Some(&speech)), Some(0..quiet.len()), "nothing else to recognize");
        assert_eq!(fresh.last_piece(&quiet, None), Some(0..quiet.len()));
        let cut = EarlySegmenter { committed: SAMPLE_RATE, ..Default::default() };
        assert_eq!(cut.last_piece(&quiet, Some(&speech)), None);
        assert_eq!(cut.last_piece(&quiet, None), None);
        speech.push(SAMPLE_RATE * 3 / 2..SAMPLE_RATE * 2);
        let r = cut.last_piece(&quiet, Some(&speech)).unwrap();
        assert!(r.start > SAMPLE_RATE && r.end < quiet.len(), "{r:?}");
        assert_eq!(cut.last_piece(&tone(3.0, 0.3), None), Some(SAMPLE_RATE..3 * SAMPLE_RATE));
    }

    #[test]
    fn splitter() {
        let mut s = tone(15.0, 0.3);
        s.extend(silence(0.5));
        s.extend(tone(10.0, 0.3));
        let pieces = split(&s, 20.0);
        assert_eq!(pieces.len(), 2);
        let cut = pieces[0].end;
        assert!(cut > 15 * SAMPLE_RATE && cut < (15.5 * SAMPLE_RATE as f32) as usize);
        assert_eq!(pieces[1].end, s.len());

        let hard = split(&tone(45.0, 0.3), 20.0);
        assert_eq!(hard.iter().map(|r| r.len()).collect::<Vec<_>>(), vec![320_000, 320_000, 80_000]);
        assert_eq!(split(&tone(3.0, 0.3), 20.0), vec![0..48_000]);
    }

    #[test]
    fn padding() {
        assert_eq!(pad(&[0.1; 100], 1.0).len(), 16_000);
        assert_eq!(pad(&[0.1; 100], 1.1).len(), 17_600);
        assert_eq!(pad(&vec![0.1; 20_000], 1.0).len(), 20_000);
    }
}
