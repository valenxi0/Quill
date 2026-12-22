//! Vocabulary matching as written and by sound: `quill-bench --vocabulary
//! <dir> [--ordinary <dir>]… [--terms <file>]`.
//!
//! `<dir>` holds `.wav` + `.txt` pairs and `terms.txt`. Greedy Parakeet hears
//! each clip once, then both matchers get the same transcript, with and
//! without S1-mini before them. Every `.txt` in an `--ordinary` directory is
//! ordinary dictation: each replacement by sound there is listed, to be
//! judged by hand. `--terms` adds terms to that part.

use std::path::{Path, PathBuf};
use std::time::Instant;

use quill_core::context::AppContext;
use quill_core::engines::EngineId;
use quill_core::pipeline::{process_segment, Cleaner, Recipe};
use quill_core::text::directive::Directive;
use quill_core::text::vocabulary::{apply, apply_by_sound, EntryKind, VocabEntry};

use super::{load_pairs, transcribe, words, BenchCleaner};
use crate::engines::{EngineHost, TranscribeRequest};
use crate::models::ModelManager;
use crate::platform::spelling::is_word;

fn lines(path: &Path) -> Result<Vec<String>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(text.lines().map(|l| l.trim().trim_start_matches('\u{feff}').to_string()).filter(|l| !l.is_empty()).collect())
}

fn entries(terms: &[String]) -> Vec<VocabEntry> {
    terms.iter().map(|t| VocabEntry::new(EntryKind::Vocabulary, t.clone(), t.clone())).collect()
}

fn has(text: &str, term: &str) -> bool {
    let (h, t) = (words(text), words(term));
    !t.is_empty() && h.windows(t.len()).any(|w| w == t.as_slice())
}

pub fn run(args: &[String]) -> Result<(), String> {
    let mut it = args.iter();
    let dir = PathBuf::from(it.next().ok_or("usage: --vocabulary <dir> [--ordinary <dir>]… [--terms <file>]")?);
    let (mut ordinary, mut extra) = (Vec::new(), Vec::new());
    while let Some(a) = it.next() {
        let v = it.next().ok_or_else(|| format!("{a} needs a value"))?;
        match a.as_str() {
            "--ordinary" => ordinary.push(PathBuf::from(v)),
            "--terms" => extra = lines(Path::new(v))?,
            other => return Err(format!("unknown argument {other}")),
        }
    }
    let start = Instant::now();
    is_word("hello");
    println!("dictionary ready in {:.1} ms", start.elapsed().as_secs_f64() * 1000.0);

    let terms = lines(&dir.join("terms.txt"))?;
    let vocabulary = entries(&terms);
    let host = EngineHost::new(ModelManager::new(crate::paths::models_dir(), || {}), crate::platform::system::inference_threads());
    let itn = quill_core::text::numbers::default_itn();
    let recipe = |knows_word| Recipe {
        directive: Some(Directive::default()),
        layout_cues: true,
        context: AppContext::General,
        writes_numbers: true,
        has_cleanup: true,
        vocabulary: vocabulary.clone(),
        knows_word,
    };
    // Terms said, then heard: as written, by sound, and the same after S1-mini.
    let (mut said, mut hits, mut wrong) = (0, [0usize; 4], [0usize; 4]);
    for (name, samples, reference) in load_pairs(&dir)? {
        let raw = transcribe(&host, EngineId::ParakeetS1, &samples, &TranscribeRequest::default())?.text;
        let cleaned = |knows_word| {
            let mut cleaner = BenchCleaner(&host);
            process_segment(&raw, Some("en"), &recipe(knows_word), Some(&mut cleaner as &mut dyn Cleaner), itn.as_deref()).text
        };
        let texts = [
            apply(&raw, &vocabulary, None).text,
            apply_by_sound(&raw, &vocabulary, &is_word).text,
            cleaned(None),
            cleaned(Some(is_word as fn(&str) -> bool)),
        ];
        println!("  {name:<16} {raw}\n  {:<16} {}", "", texts[1]);
        for t in &terms {
            let expected = has(&reference, t);
            said += usize::from(expected);
            for (i, text) in texts.iter().enumerate() {
                match (expected, has(text, t)) {
                    (true, true) => hits[i] += 1,
                    (false, true) => wrong[i] += 1,
                    _ => {}
                }
            }
        }
    }
    for (i, label) in ["as written", "by sound", "as written, after S1-mini", "by sound, after S1-mini"].iter().enumerate() {
        println!("{label:<26} terms {}/{said}  wrong {}", hits[i], wrong[i]);
    }

    let mut all = terms.clone();
    all.extend(extra);
    let vocabulary = entries(&all);
    let (mut texts, mut count, mut replaced, mut slowest) = (0, 0, 0, 0.0f64);
    for dir in ordinary {
        let mut files: Vec<PathBuf> =
            std::fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?.filter_map(|e| e.ok().map(|e| e.path())).collect();
        files.sort();
        for file in files.iter().filter(|p| p.extension().is_some_and(|x| x == "txt")) {
            let text = std::fs::read_to_string(file).map_err(|e| e.to_string())?;
            let written = apply(&text, &vocabulary, None).text;
            let start = Instant::now();
            let sound = apply_by_sound(&text, &vocabulary, &is_word).text;
            slowest = slowest.max(start.elapsed().as_secs_f64() * 1000.0);
            texts += 1;
            count += text.split_whitespace().count();
            // Vocabulary replaces words in place, so what differs lines up.
            let (a, b): (Vec<&str>, Vec<&str>) = (written.split_whitespace().collect(), sound.split_whitespace().collect());
            let (mut i, mut j) = (0, 0);
            while j < b.len() {
                if a.get(i) == b.get(j) {
                    (i, j) = (i + 1, j + 1);
                    continue;
                }
                // The stretch ends where the next two words agree again.
                let end = (i + 1..=a.len()).find(|&k| a[k..].iter().take(2).eq(b[j + 1..].iter().take(2))).unwrap_or(a.len());
                println!("  replaced: {} -> {}   ({})", a[i..end].join(" "), b[j], a[i.saturating_sub(4)..(end + 3).min(a.len())].join(" "));
                replaced += 1;
                (i, j) = (end, j + 1);
            }
        }
    }
    if texts > 0 {
        println!("ordinary dictation: {texts} texts, {count} words, {} terms: {replaced} replaced by sound, slowest text {slowest:.1} ms", all.len());
    }
    Ok(())
}
