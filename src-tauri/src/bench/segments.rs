//! How long the wait after release is, and what it costs in accuracy, for
//! different early-segment windows: `quill-bench --segments <dir>
//! [--windows min/search[/again[/last]],…] [--limit N] [--threads N] [--shard i/n]
//! [--terms a,b,…]`. The terms are listened for, as with the switch. A
//! minimum of `inf` never cuts early; `again` is how many
//! seconds before a piece are heard again: the app's number unless given, 0
//! for none. `last` is the same for the piece left at release.
//!
//! Replays each clip as if it were being spoken: the same segmenter, voice
//! activity detector, recognizer and seam joining as a dictation, with a
//! segment check about once a second. `<dir>` holds `.wav` + `.txt` pairs.
//! Accuracy doesn't depend on load, so shards can run at the same time;
//! waits need the machine to themselves.

use std::collections::HashMap;
use std::ops::Range;
use std::path::PathBuf;
use std::time::Instant;

use quill_core::engines::EngineId;
use quill_core::segments::{EarlySegmenter, Piece, CONTEXT_SECONDS, EARLY_MIN_SECONDS, LAST_CONTEXT_SECONDS, PAUSE_SEARCH_SECONDS};
use quill_core::speech::SAMPLE_RATE;
use quill_core::text::finish::join_seams;

use super::{load_pairs, percentile, transcribe, word_errors};
use crate::engines::{carry_on, EngineHost, TranscribeRequest, Transcript};
use crate::models::ModelManager;
use crate::vad::Vad;

/// The monitor wakes every 83 ms and looks for a cut once a second has passed.
const CHECK_EVERY: usize = SAMPLE_RATE * 83 * 13 / 1000;

type ReadyAtSeconds = f64;
type Timed = (Piece, ReadyAtSeconds);

#[derive(Clone, Copy)]
struct Window {
    min: f32,
    search: f32,
    context: f32,
    last: f32,
}

impl Window {
    fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split('/');
        let (min, search) = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
        let context = parts.next().map_or(Some(CONTEXT_SECONDS), |c| c.parse().ok())?;
        let last = parts.next().map_or(Some(LAST_CONTEXT_SECONDS.min(context)), |l| l.parse().ok())?;
        let window = Self { min, search, context, last };
        (parts.next().is_none() && [min, search, context, last].iter().all(|v| v.is_finite() && *v >= 0.0)).then_some(window)
    }
}

#[test]
fn invalid_segment_options_fail_before_loading_models() {
    for flag in ["--limit", "--threads"] {
        let error = run(&[".".into(), flag.into(), "0".into()]).unwrap_err();
        assert_eq!(error, format!("{flag} needs a positive integer"));
    }
    assert!(Window::parse("4/2/0/0").is_some());
    for value in ["NaN/1", "2/-1", "1/2/3/4/5"] {
        assert!(Window::parse(value).is_none());
    }
}

fn replay(samples: &[f32], windows: &[Window]) -> Result<Vec<Vec<Timed>>, String> {
    let mut vad = Vad::new().ok_or("the voice activity detector did not start")?;
    let mut segmenters: Vec<EarlySegmenter> = windows.iter().map(|w| EarlySegmenter::with_windows(w.min, w.search, w.context, w.last)).collect();
    let mut pieces: Vec<Vec<Timed>> = vec![Vec::new(); windows.len()];
    let mut now = CHECK_EVERY;
    while now < samples.len() {
        vad.accept(&samples[vad.fed()..now]);
        for (segmenter, pieces) in segmenters.iter_mut().zip(&mut pieces) {
            let Some(range) = segmenter.poll(&samples[..now]) else { continue };
            let has_speech = vad.map.has_speech(&range);
            pieces.extend(segmenter.with_context(range, has_speech).map(|p| (p, now as f64 / SAMPLE_RATE as f64)));
        }
        now += CHECK_EVERY;
    }
    let speech = vad.finish(samples).clone();
    let released = samples.len() as f64 / SAMPLE_RATE as f64;
    for (segmenter, pieces) in segmenters.iter_mut().zip(&mut pieces) {
        let last = segmenter.last_piece(samples, Some(&speech));
        pieces.extend(last.and_then(|r| segmenter.last_with_context(r)).map(|p| (p, released)));
    }
    Ok(pieces)
}

pub fn run(args: &[String]) -> Result<(), String> {
    let mut it = args.iter();
    let dir = PathBuf::from(it.next().ok_or("usage: --segments <dir> [--windows min/search[/again[/last]],…] [--limit N] [--threads N] [--shard i/n] [--terms a,b,…]")?);
    let mut windows = vec![Window { min: EARLY_MIN_SECONDS, search: PAUSE_SEARCH_SECONDS, context: CONTEXT_SECONDS, last: LAST_CONTEXT_SECONDS }];
    let mut limit = usize::MAX;
    let threads = crate::platform::system::inference_threads();
    let mut few_threads = None;
    let mut shard = (0usize, 1usize);
    let mut terms: Vec<String> = Vec::new();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--windows" => {
                let list = it.next().ok_or("--windows needs min/search[/again[/last]],…")?;
                windows = list
                    .split(',')
                    .map(Window::parse)
                    .collect::<Option<_>>()
                    .ok_or("--windows needs min/search[/again[/last]],…")?;
            }
            "--limit" => limit = super::positive_count(a, it.next().ok_or("--limit needs a number")?)?,
            "--threads" => few_threads = Some(super::positive_count(a, it.next().ok_or("--threads needs a number")?)?),
            "--shard" => {
                shard = it
                    .next()
                    .and_then(|s| s.split_once('/'))
                    .and_then(|(i, n)| Some((i.parse().ok()?, n.parse().ok()?)))
                    .filter(|(i, n)| i < n)
                    .ok_or("--shard needs i/n, counting from 0")?;
            }
            "--terms" => terms = it.next().ok_or("--terms needs a,b,…")?.split(',').map(str::to_string).collect(),
            other => return Err(format!("unknown argument {other}")),
        }
    }
    let mut clips = load_pairs(&dir)?;
    clips.sort_by_key(|c| c.1.len());
    let step = clips.len().div_ceil(limit).max(1);
    let clips: Vec<_> = clips.into_iter().step_by(step).skip(shard.0).step_by(shard.1).collect();

    if clips.is_empty() {
        return Err("no clips to benchmark in this shard".into());
    }
    let models = ModelManager::new(crate::paths::models_dir(), || {});
    let host = match few_threads {
        Some(n) => EngineHost::with_few_threads(models, threads, n),
        None => EngineHost::new(models, threads),
    };
    host.set_hotwords(!terms.is_empty());
    host.with_recognizer(EngineId::ParakeetS1, |_| ())?;
    let request = TranscribeRequest { vocabulary_terms: terms, ..Default::default() };

    #[derive(Default)]
    struct Totals {
        waits: Vec<f64>,
        tails: Vec<f64>,
        pieces: usize,
        errors: usize,
        words: usize,
        from_first: usize,
        stops: usize,
        texts: Vec<String>,
    }
    let mut totals: Vec<Totals> = windows.iter().map(|_| Totals::default()).collect();
    for (_, samples, reference) in &clips {
        let mut decoded_once: HashMap<Range<usize>, (Transcript, f64)> = HashMap::new();
        let mut first = String::new();
        for (i, pieces) in replay(samples, &windows)?.into_iter().enumerate() {
            let released = samples.len() as f64 / SAMPLE_RATE as f64;
            let (mut free_at, mut heard) = (0.0f64, Vec::new());
            let t = &mut totals[i];
            t.pieces += pieces.len();
            t.tails.push(pieces.last().filter(|p| p.1 == released).map_or(0.0, |(p, _)| (p.end - p.start) as f64 / SAMPLE_RATE as f64));
            for (piece, ready_at) in pieces {
                let mut took = 0.0;
                carry_on(&mut heard, &piece, |range| {
                    if !decoded_once.contains_key(&range) {
                        let start = Instant::now();
                        let transcript = transcribe(&host, EngineId::ParakeetS1, &samples[range.clone()], &request)?;
                        decoded_once.insert(range.clone(), (transcript, start.elapsed().as_secs_f64()));
                    }
                    let (transcript, spent) = &decoded_once[&range];
                    took += spent;
                    Ok::<_, String>(transcript.clone())
                })?;
                free_at = free_at.max(ready_at) + took;
            }
            let text = join_seams(&heard.iter().map(|h| h.text.clone()).collect::<Vec<_>>());
            if i == 0 {
                first = text.clone();
            }
            let (errors, words) = word_errors(reference, &text);
            t.waits.push((free_at - released).max(0.0));
            t.errors += errors;
            t.words += words;
            t.stops += text.split_whitespace().filter(|w| w.ends_with(['.', '?', '!'])).count();
            t.from_first += word_errors(&first, &text).0;
            t.texts.push(text);
        }
    }
    println!("{} clips, {:.0} s of audio", clips.len(), clips.iter().map(|c| c.1.len()).sum::<usize>() as f64 / SAMPLE_RATE as f64);
    let label = |w: &Window| match w {
        w if w.min.is_infinite() => "no early cuts".to_string(),
        w => format!("{} s, search {} s, again {}/{} s", w.min, w.search, w.context, w.last),
    };
    for (w, t) in windows.iter().zip(&mut totals) {
        let mut waits = t.waits.clone();
        waits.sort_by(f64::total_cmp);
        t.tails.sort_by(f64::total_cmp);
        println!(
            "{:<30} pieces {:>4}  tail p50 {:>5.1} s  wait mean {:>5.2} p50 {:>5.2} p90 {:>5.2} worst {:>5.2} s  differs from reference {}/{} = {:.2}%  from the first {}  sentence ends {}",
            label(w),
            t.pieces,
            percentile(&t.tails, 0.5),
            waits.iter().sum::<f64>() / waits.len().max(1) as f64,
            percentile(&waits, 0.5),
            percentile(&waits, 0.9),
            waits.last().copied().unwrap_or_default(),
            t.errors,
            t.words,
            100.0 * t.errors as f64 / t.words.max(1) as f64,
            t.from_first,
            t.stops
        );
    }
    let report: Vec<_> = clips
        .iter()
        .enumerate()
        .map(|(c, (name, samples, reference))| {
            let runs: Vec<_> = windows
                .iter()
                .zip(&totals)
                .map(|(w, t)| serde_json::json!({ "windows": label(w), "waitS": t.waits[c], "errors": word_errors(reference, &t.texts[c]).0, "text": t.texts[c] }))
                .collect();
            serde_json::json!({ "clip": name, "seconds": samples.len() as f64 / SAMPLE_RATE as f64, "reference": reference, "runs": runs })
        })
        .collect();
    super::write_report(&format!("segments-{}.json", shard.0), &serde_json::json!({ "clips": report }))
}
