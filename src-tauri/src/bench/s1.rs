//! S1-mini with and without prompt lookup: `quill-bench --s1-lookup <dir>
//! [--drafts match/draft/margin,…] [--passes N] [--limit N]`.
//!
//! Cleans every `.txt` in `<dir>` each way. The ways take turns on every
//! text, so other programs using the GPU slow them all alike.

use std::path::PathBuf;
use std::time::Instant;

use quill_core::context::AppContext;
use quill_core::pipeline::{cleanup_budget, process_segment, CleanError, Cleaner, Recipe};
use quill_core::text::chunker::{chunk, WORD_BUDGET};
use quill_core::text::directive::Directive;
use quill_core::text::numbers::default_itn;

use super::percentile;
use crate::engines::s1::{Lookup, S1Mini, LOGITS};
use crate::engines::TextCleaner;

fn parse_lookup(value: &str) -> Option<Lookup> {
    let mut fields = value.split('/');
    let lookup = Lookup {
        match_tokens: fields.next()?.parse().ok()?,
        max_draft: fields.next()?.parse().ok()?,
        margin: fields.next()?.parse().ok()?,
    };
    // The batch also needs one output for the token preceding the draft.
    (fields.next().is_none() && lookup.match_tokens > 0 && lookup.max_draft < LOGITS as usize
        && lookup.margin.is_finite() && lookup.margin >= 0.0).then_some(lookup)
}

#[test]
fn lookup_reserves_one_logit_and_rejects_malformed_fields() {
    assert!(parse_lookup("1/63/0").is_some());
    for value in ["0/1/0", "1/64/0", "1/1/NaN", "1/1/-1", "1/1/0/1"] {
        assert!(parse_lookup(value).is_none());
    }
}

fn median(v: &[f64]) -> f64 {
    let mut v = v.to_vec();
    v.sort_by(f64::total_cmp);
    percentile(&v, 0.5)
}

pub fn lookup(args: &[String]) -> Result<(), String> {
    let mut it = args.iter();
    let dir = PathBuf::from(it.next().ok_or("usage: --s1-lookup <dir> [--drafts match/draft/margin,…] [--passes N] [--limit N]")?);
    let mut ways = vec![Some(Lookup::default())];
    let (mut passes, mut limit) = (5usize, usize::MAX);
    while let Some(a) = it.next() {
        let v = it.next().ok_or_else(|| format!("{a} needs a value"))?;
        match a.as_str() {
            "--drafts" => {
                ways = v
                    .split(',')
                    .map(|w| parse_lookup(w).map(Some))
                    .collect::<Option<_>>()
                    .ok_or_else(|| format!("--drafts needs match/draft/margin with match > 0, draft < {LOGITS} and finite margin >= 0"))?;
            }
            "--passes" => passes = super::positive_count(a, v)?,
            "--limit" => limit = super::positive_count(a, v)?,
            other => return Err(format!("unknown argument {other}")),
        }
    }
    ways.insert(0, None);

    let mut texts: Vec<String> = std::fs::read_dir(&dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "txt"))
        .filter_map(|p| std::fs::read_to_string(p).ok())
        .flat_map(|t| chunk(t.trim().trim_start_matches('\u{feff}'), WORD_BUDGET))
        .collect();
    if texts.is_empty() { return Err("no text chunks to benchmark".into()); }
    texts.sort_by_key(|t| t.split_whitespace().count());
    let step = texts.len().div_ceil(limit).max(1);
    let texts: Vec<String> = texts.into_iter().step_by(step).collect();

    let models = crate::models::ModelManager::new(crate::paths::models_dir(), || {});
    let mut s1 = S1Mini::new(models.weights(quill_core::engines::AssetId::S1Mini), crate::platform::system::inference_threads());
    s1.load()?;
    println!("{} texts, {passes} passes, on {}", texts.len(), s1.accelerator());

    let mut times = vec![vec![Vec::new(); texts.len()]; ways.len()];
    let mut outputs = vec![vec![String::new(); texts.len()]; ways.len()];
    for pass in 0..passes {
        for (t, text) in texts.iter().enumerate() {
            for turn in 0..ways.len() {
                let w = (turn + pass + t) % ways.len();
                s1.lookup = ways[w];
                let deadline = Instant::now() + cleanup_budget(text.split_whitespace().count());
                let start = Instant::now();
                let out = s1.clean(text, Directive::default(), deadline).map_err(|e| e.to_string())?;
                times[w][t].push(start.elapsed().as_secs_f64() * 1000.0);
                outputs[w][t] = out;
            }
        }
    }

    let count = |t: &String| t.split_whitespace().count();
    let medians: Vec<Vec<f64>> = times.iter().map(|w| w.iter().map(|t| median(t)).collect()).collect();
    let mut report = Vec::new();
    for (w, way) in ways.iter().enumerate() {
        let label = way.map_or("plain".to_string(), |l| format!("lookup {}/{}/{}", l.match_tokens, l.max_draft, l.margin));
        let total: f64 = medians[w].iter().sum();
        let ratios: Vec<f64> = medians[0].iter().zip(&medians[w]).map(|(a, b)| a / b).collect();
        let different: Vec<usize> = (0..texts.len()).filter(|&t| outputs[w][t] != outputs[0][t]).collect();
        print!(
            "{label:<17} p50 {:>4.0} ms  sum {total:>6.0} ms  {:.2}x in all, {:.2}x median, worst {:.2}x  different outputs {}/{}  ",
            median(&medians[w]),
            medians[0].iter().sum::<f64>() / total,
            median(&ratios),
            ratios.iter().copied().fold(f64::INFINITY, f64::min),
            different.len(),
            texts.len()
        );
        for (from, to) in [(0, 20), (20, 80), (80, usize::MAX)] {
            let group: Vec<f64> = (0..texts.len()).filter(|&t| (from..to).contains(&count(&texts[t]))).map(|t| medians[w][t]).collect();
            if !group.is_empty() {
                print!("| {from}+ words (n={}) {:.0} ms ", group.len(), group.iter().sum::<f64>() / group.len() as f64);
            }
        }
        println!();
        report.push(serde_json::json!({ "way": label, "ms": medians[w], "outputs": outputs[w], "different": different }));
    }
    super::write_report("s1-lookup.json", &serde_json::json!({ "texts": texts, "ways": report }))
}

struct Live(S1Mini, Vec<(String, String)>);

impl Cleaner for Live {
    fn clean(&mut self, text: &str, directive: Directive, deadline: Instant) -> Result<String, CleanError> {
        let out = self.0.clean(text, directive, deadline)?;
        self.1.push((text.to_string(), out.clone()));
        Ok(out)
    }
}

/// `quill-bench --cleanup <dir>`: every `.txt` in `<dir>`, a transcript as it
/// was heard, through Polished cleanup and its guard. Shows what cleanup
/// changes in real dictations.
pub fn cleanup(args: &[String]) -> Result<(), String> {
    let dir = PathBuf::from(args.first().ok_or("usage: --cleanup <dir>")?);
    let models = crate::models::ModelManager::new(crate::paths::models_dir(), || {});
    let mut s1 = S1Mini::new(models.weights(quill_core::engines::AssetId::S1Mini), crate::platform::system::inference_threads());
    s1.load()?;
    let mut cleaner = Live(s1, Vec::new());
    let itn = default_itn();
    let recipe = Recipe {
        directive: Some(Directive::default()),
        layout_cues: true,
        context: AppContext::General,
        writes_numbers: true,
        lowercase_casual: false,
        vocabulary: vec![],
        knows_word: None,
    };
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "txt"))
        .collect();
    files.sort();
    let mut report = Vec::new();
    for path in files {
        let raw = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
        let start = Instant::now();
        let out = process_segment(raw.trim(), Some("en"), &recipe, Some(&mut cleaner), itn.as_deref());
        report.push(serde_json::json!({
            "clip": path.file_stem().unwrap_or_default().to_string_lossy(),
            "raw": out.raw,
            "text": out.text,
            "kept": out.kept.iter().map(|k| format!("{k:?}")).collect::<Vec<_>>(),
            "retries": out.retries,
            "calls": std::mem::take(&mut cleaner.1),
            "ms": start.elapsed().as_secs_f64() * 1000.0,
        }));
    }
    super::write_report("cleanup.json", &serde_json::json!(report))
}
