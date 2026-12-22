//! Where speech is, and whether there is any. All audio is 16 kHz mono;
//! sample indices count from the start of the recording.

use std::ops::Range;

pub const SAMPLE_RATE: usize = 16_000;
const MIN_SPEECH_SECONDS: f32 = 0.25;
const MIN_SPEECH_PEAK: f32 = 0.01;

/// True when a recording is long and loud enough to be worth recognizing.
pub fn has_speech(samples: &[f32]) -> bool {
    let secs = samples.len() as f32 / SAMPLE_RATE as f32;
    secs >= MIN_SPEECH_SECONDS && peak(samples) >= MIN_SPEECH_PEAK
}

fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0f32, |m, s| m.max(s.abs()))
}

pub fn rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
}

pub fn rms_dbfs(samples: &[f32]) -> f32 {
    20.0 * rms(samples).max(1e-9).log10()
}

/// Kept before the first and after the last detected speech, so soft onsets
/// and trailing consonants reach the recognizer.
pub const PAD_BEFORE: usize = SAMPLE_RATE * 300 / 1000;
pub const PAD_AFTER: usize = SAMPLE_RATE * 450 / 1000;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SpeechMap {
    /// Finished speech stretches, in order.
    pub intervals: Vec<Range<usize>>,
    /// Speech still going on, started no later than this sample.
    pub open_from: Option<usize>,
}

impl SpeechMap {
    pub fn push(&mut self, interval: Range<usize>) {
        if !interval.is_empty() {
            self.intervals.push(interval);
        }
    }

    fn overlapping(&self, range: &Range<usize>) -> impl Iterator<Item = Range<usize>> + '_ {
        let open = self.open_from.map(|s| s..usize::MAX);
        let range = range.clone();
        self.intervals
            .iter()
            .cloned()
            .chain(open)
            .filter(move |i| i.start < range.end && range.start < i.end)
            .map(move |i| i.start.max(range.start)..i.end.min(range.end))
    }

    pub fn has_speech(&self, range: &Range<usize>) -> bool {
        self.overlapping(range).next().is_some()
    }

    /// The part of `range` worth recognizing: first to last speech, padded,
    /// or `None` when it holds no speech.
    pub fn crop(&self, range: &Range<usize>) -> Option<Range<usize>> {
        let mut found = self.overlapping(range);
        let first = found.next()?;
        let (start, end) = found.fold((first.start, first.end), |(s, e), i| (s.min(i.start), e.max(i.end)));
        Some(start.saturating_sub(PAD_BEFORE).max(range.start)..(end + PAD_AFTER).min(range.end))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: usize = SAMPLE_RATE;

    #[test]
    fn speech_gate() {
        assert!(!has_speech(&vec![0.5; 3_000]), "too short");
        assert!(!has_speech(&vec![0.005; 16_000]), "too quiet");
        assert!(has_speech(&vec![0.02; 16_000]));
    }

    #[test]
    fn empty_map_has_no_speech() {
        assert!(!SpeechMap::default().has_speech(&(0..10 * S)));
        assert_eq!(SpeechMap::default().crop(&(0..10 * S)), None);
    }

    #[test]
    fn crops_to_padded_speech_within_the_range() {
        let mut m = SpeechMap::default();
        m.push(2 * S..3 * S);
        m.push(5 * S..6 * S);
        assert_eq!(m.crop(&(0..10 * S)), Some(2 * S - PAD_BEFORE..6 * S + PAD_AFTER));
        assert_eq!(m.crop(&(0..4 * S)), Some(2 * S - PAD_BEFORE..3 * S + PAD_AFTER));
        assert_eq!(m.crop(&(3 * S..5 * S)), None);
        // Padding never leaves the range.
        assert_eq!(m.crop(&(2 * S..6 * S)), Some(2 * S..6 * S));
    }

    #[test]
    fn open_speech_counts_to_the_end() {
        let m = SpeechMap { intervals: vec![], open_from: Some(4 * S) };
        assert!(m.has_speech(&(3 * S..5 * S)));
        assert!(!m.has_speech(&(0..4 * S)));
        assert_eq!(m.crop(&(0..8 * S)), Some(4 * S - PAD_BEFORE..8 * S));
    }
}
