//! What is left of a rejected cleanup once the edits the guard objects to
//! are taken out.

use super::guard::{keeps_meaning, reason, words};
use super::numbers::Itn;

struct Token<'a> {
    text: &'a str,
    /// Lowercase, without punctuation.
    plain: String,
    /// The white space after it.
    gap: &'a str,
}

fn split(text: &str) -> Vec<Token<'_>> {
    text.split_inclusive(char::is_whitespace)
        .fold(Vec::new(), |mut out: Vec<Token>, piece| {
            let word = piece.trim_end();
            if word.is_empty() {
                if let Some(last) = out.last_mut().filter(|_| piece.contains('\n')) {
                    last.gap = "\n\n";
                }
                return out;
            }
            let plain = word.replace('\u{2019}', "'").chars().filter(|c| c.is_alphanumeric() || *c == '\'').collect::<String>().to_lowercase();
            out.push(Token { text: word, plain, gap: &piece[word.len()..] });
            out
        })
}

/// A stretch of the transcript and what cleanup made of it.
struct Edit {
    said: std::ops::Range<usize>,
    cleaned: std::ops::Range<usize>,
}

/// Edits with a single unchanged word between them are one: S1-mini cut the
/// whole stretch, and half of it back reads worse than all of it.
fn edits(said: &[Token], cleaned: &[Token]) -> Vec<Edit> {
    let (n, m) = (said.len(), cleaned.len());
    let same = |i: usize, j: usize| !said[i].plain.is_empty() && said[i].plain == cleaned[j].plain;
    let mut longest = vec![vec![0u16; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            longest[i][j] = if same(i, j) { longest[i + 1][j + 1] + 1 } else { longest[i + 1][j].max(longest[i][j + 1]) };
        }
    }
    let mut out: Vec<Edit> = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < n || j < m {
        if i < n && j < m && same(i, j) {
            (i, j) = (i + 1, j + 1);
            continue;
        }
        let (from, at) = (i, j);
        while (i < n || j < m) && !(i < n && j < m && same(i, j)) {
            if j == m || (i < n && longest[i + 1][j] >= longest[i][j + 1]) {
                i += 1;
            } else {
                j += 1;
            }
        }
        match out.last_mut().filter(|e| e.said.end + 1 >= from) {
            Some(last) => (last.said.end, last.cleaned.end) = (i, j),
            None => out.push(Edit { said: from..i, cleaned: at..j }),
        }
    }
    out
}

/// The cleaned text with the edits not in `kept` undone. The words next to
/// an undone edit go back too, for their capitals and punctuation.
fn build(said: &[Token], cleaned: &[Token], edits: &[Edit], kept: &[bool]) -> String {
    let mut out = String::new();
    let (mut i, mut j) = (0, 0);
    let mut undone_before = false;
    let end = Edit { said: said.len()..said.len(), cleaned: cleaned.len()..cleaned.len() };
    for (k, edit) in edits.iter().chain([&end]).enumerate() {
        let undo = kept.get(k).is_some_and(|kept| !kept);
        let same = edit.said.start - i;
        for w in 0..same {
            let beside = (undone_before && w == 0) || (undo && w + 1 == same);
            out.push_str(if beside { said[i + w].text } else { cleaned[j + w].text });
            out.push_str(if cleaned[j + w].gap.is_empty() { " " } else { cleaned[j + w].gap });
        }
        for w in if undo { &said[edit.said.clone()] } else { &cleaned[edit.cleaned.clone()] } {
            out.push_str(w.text);
            out.push_str(if w.gap.is_empty() { " " } else { w.gap });
        }
        (i, j, undone_before) = (edit.said.end, edit.cleaned.end, undo);
    }
    out.trim().to_string()
}

/// No word comes up more often than it was said: half of a moved phrase
/// would say it twice.
fn repeats_nothing(said: &str, result: &str) -> bool {
    let (said, result) = (words(said), words(result));
    let count = |all: &[super::guard::Word], plain: &str| all.iter().filter(|w| w.plain == plain).count();
    result.iter().all(|w| w.plain.len() < 4 || count(&said, &w.plain) == 0 || count(&result, &w.plain) <= count(&said, &w.plain))
}

/// The guard lets a word be replaced by another, as in "T3 open door" to
/// "T3-OH door", and a cut take the end of a sentence with it. In a cleanup
/// that already went wrong neither is worth the risk.
fn harmless(before: &[Token], after: &[Token], edit: &Edit) -> bool {
    let text = |t: &[Token]| t.iter().map(|t| t.text).collect::<Vec<_>>().join(" ");
    let ends = |t: Option<&Token>| t.is_none_or(|t| t.text.ends_with(['.', '!', '?', '"', '\u{201d}']));
    let (cut, put) = (&before[edit.said.clone()], &after[edit.cleaned.clone()]);
    if put.is_empty() {
        let at = edit.cleaned.start;
        return !cut.last().is_some_and(|w| ends(Some(w))) || ends(at.checked_sub(1).map(|k| &after[k]));
    }
    keeps_meaning(&text(cut), &text(after))
}

/// `cleaned`, which the guard rejected, with only the edits it allows.
/// `None` when nothing worth having is left.
pub fn salvage(said: &str, cleaned: &str, itn: Option<&dyn Itn>) -> Option<String> {
    let (before, after) = (split(said), split(cleaned));
    let edits = edits(&before, &after);
    let mut kept = vec![false; edits.len()];
    let fits = |kept: &[bool]| {
        let text = build(&before, &after, &edits, kept);
        reason(said, &text, itn).is_none() && repeats_nothing(said, &text)
    };
    if !fits(&kept) {
        return None;
    }
    for k in 0..edits.len() {
        kept[k] = true;
        kept[k] = harmless(&before, &after, &edits[k]) && fits(&kept);
    }
    let text = build(&before, &after, &edits, &kept);
    (text != said).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_bad_edit_is_undone() {
        let said = "And make draw like maybe like some waves to like make it like look really cold, you know?";
        assert_eq!(
            salvage(said, "And make some waves to make it look really cold, you know?", None).as_deref(),
            Some("And make draw like maybe like some waves to make it look really cold, you know?")
        );
        assert_eq!(
            salvage("Question, do you think we should paint the the boat?", "Do you think we should paint the boat?", None).as_deref(),
            Some("Question, do you think we should paint the boat?")
        );
    }

    #[test]
    fn a_risky_edit_is_undone_too() {
        assert_eq!(
            salvage("Question, do you think we should paint the Okay. Hold off, the the boat is wet.", "Do you think we should paint the Hold off, the boat is wet.", None).as_deref(),
            Some("Question, do you think we should paint the Okay. Hold off, the boat is wet.")
        );
        assert_eq!(
            salvage("Update the T3 oh open door page and blue Lantern and then the the app.", "Update the T3-OH door page, and then the app.", None).as_deref(),
            Some("Update the T3 oh open door page, and blue Lantern and then the app.")
        );
    }

    #[test]
    fn an_answer_leaves_nothing() {
        let said = "What is the capital of France?";
        assert!(salvage(said, "Paris.", None).is_none_or(|t| t.contains("What is the capital of France")));
    }
}
