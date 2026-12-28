//! Joins recognitions of overlapping audio. Heard on its own, a piece of a
//! dictation often gets a full stop where the speaker only paused, and words
//! at its edges get lost. So each piece is recognized again together with the
//! next one, and the two texts are joined in the middle of what they share,
//! where both had audio on either side.

use std::ops::Range;

use crate::text::finish::mend_seam;
use crate::text::tokens::normalize;

/// A word and when it starts, in seconds.
#[derive(Debug, Clone, PartialEq)]
pub struct Word {
    pub text: String,
    pub start: f32,
}

/// The same word in two recognitions starts within this many seconds.
const SAME_MOMENT: f32 = 0.25;
/// Roughly how long a word lasts.
const LAST_WORD: f32 = 0.5;

/// Words from a recognizer's tokens, where a leading space starts a word.
/// Empty unless they spell out `text`, so a caller never joins on bad times.
pub fn words(text: &str, tokens: &[String], times: &[f32]) -> Vec<Word> {
    if tokens.len() != times.len() {
        return Vec::new();
    }
    let mut out: Vec<Word> = Vec::new();
    for (token, time) in tokens.iter().zip(times) {
        let piece = token.trim_start_matches([' ', '\u{2581}']);
        match out.last_mut() {
            Some(word) if piece.len() == token.len() => word.text.push_str(piece),
            _ => out.push(Word { text: piece.to_string(), start: *time }),
        }
    }
    out.retain(|w| !w.text.is_empty());
    out.dedup_by(|mark, word| {
        let closes = mark.text.chars().all(|c| ",.;:!?%)".contains(c));
        if closes {
            word.text.push_str(&mark.text);
        }
        closes
    });
    // sherpa-onnx drops the space before a "$" from the text alone.
    let same = text.chars().filter(|c| !c.is_whitespace()).eq(out.iter().flat_map(|w| w.text.chars()).filter(|c| !c.is_whitespace()));
    if same { out } else { Vec::new() }
}

pub fn text(words: &[Word]) -> String {
    words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ")
}

/// Carries `before` on with `after`, which heard the seconds in `shared`
/// again. They meet at the word both have nearest the middle of it, or at the
/// middle itself when they agree on none. Silence after the last word of
/// `before` doesn't count, or a long pause would put the middle past it.
pub fn stitch(before: &mut Vec<Word>, mut after: Vec<Word>, shared: Range<f32>) {
    let end = before.last().map_or(shared.end, |w| shared.end.min(w.start + LAST_WORD)).max(shared.start);
    let middle = (shared.start + end) / 2.0;
    let meeting = before
        .iter()
        .enumerate()
        .filter(|(_, b)| b.start >= shared.start)
        .flat_map(|(i, b)| after.iter().enumerate().filter(|(_, a)| same_word(b, a)).map(move |(j, a)| (i, j, (b.start - middle).abs(), (a.start - b.start).abs())))
        .min_by(|x, y| x.2.total_cmp(&y.2).then(x.3.total_cmp(&y.3)));
    if let Some((i, j, ..)) = meeting {
        // What comes before the word is kept, so its capital is too.
        after[j].text = with_first_letter_of(&after[j].text, &before[i].text);
        before.truncate(i);
        after.drain(..j);
    } else {
        before.retain(|w| w.start < middle);
        after.retain(|w| w.start >= middle);
        if let (Some(last), Some(first)) = (before.last_mut(), after.first_mut()) {
            first.text = mend_seam(&mut last.text, &first.text);
        }
    }
    before.append(&mut after);
}

fn letters(word: &Word) -> String {
    normalize(&word.text)
}

fn same_word(a: &Word, b: &Word) -> bool {
    (a.start - b.start).abs() < SAME_MOMENT && !letters(a).is_empty() && letters(a) == letters(b)
}

/// `word`, starting with the capital or small letter `other` starts with.
/// "us" and "US" differ in more than that, and stay as they are.
fn with_first_letter_of(word: &str, other: &str) -> String {
    let rest = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).skip(1).collect::<String>();
    if rest(word) != rest(other) {
        return word.to_string();
    }
    let Some(letter) = other.chars().find(|c| c.is_alphanumeric()) else { return word.to_string() };
    let Some((at, old)) = word.char_indices().find(|(_, c)| c.is_alphanumeric()) else { return word.to_string() };
    format!("{}{letter}{}", &word[..at], &word[at + old.len_utf8()..])
}

/// A name put in place of other words starts within this many seconds of them.
const SAME_NAME: f32 = 0.5;

/// Puts the `names` of `hinted`, a second hearing that favours them, into
/// `heard` where the two differ. Nothing else is taken: a hearing that favours
/// names drops speech after pauses. A name replaces at most one word more than
/// it has, and never lands where `heard` has nothing. Says whether it did.
pub fn swap_names(heard: &mut Vec<Word>, hinted: &[Word], names: &[String]) -> bool {
    let (old, new): (Vec<String>, Vec<String>) = (heard.iter().map(letters).collect(), hinted.iter().map(letters).collect());
    let names: Vec<String> = names.iter().map(|n| normalize(n)).filter(|n| !n.is_empty()).collect();
    let mut swaps: Vec<(Range<usize>, Range<usize>)> = Vec::new();
    let named = |now: &Range<usize>| {
        let said = new[now.clone()].concat();
        names.iter().any(|n| said.strip_prefix(n.as_str()).is_some_and(|rest| rest.is_empty() || rest == "s"))
    };
    for (was, now) in differences(&old, &new) {
        if now.is_empty() {
            continue;
        }
        // Both may agree on part of a name: "T three code", "T3 Code".
        let agree = |i: Option<usize>, j: Option<usize>| i.zip(j).is_some_and(|(i, j)| old.get(i).is_some_and(|w| Some(w) == new.get(j)));
        let before = (1..=2).take_while(|k| agree(was.start.checked_sub(*k), now.start.checked_sub(*k))).count();
        let after = (0..2).take_while(|k| agree(Some(was.end + k), Some(now.end + k))).count();
        let whole = (0..=before).flat_map(|b| (0..=after).map(move |a| (b, a))).find(|(b, a)| named(&(now.start - b..now.end + a)));
        let Some((b, a)) = whole else { continue };
        let (was, now) = (was.start - b..was.end + a, now.start - b..now.end + a);
        if swaps.last().is_none_or(|(last, _)| last.end <= was.start) && !was.is_empty() && was.len() <= now.len() + 1 && (heard[was.start].start - hinted[now.start].start).abs() < SAME_NAME {
            swaps.push((was, now));
        }
    }
    for (was, now) in swaps.iter().rev() {
        let last = &heard[was.end - 1].text;
        let marks = last[last.trim_end_matches(|c: char| !c.is_alphanumeric()).len()..].to_string();
        let start = heard[was.start].start;
        let mut name: Vec<Word> = hinted[now.clone()].to_vec();
        name[0].start = start;
        if let Some(end) = name.last_mut() {
            end.text = format!("{}{marks}", end.text.trim_end_matches(|c: char| !c.is_alphanumeric()));
        }
        heard.splice(was.clone(), name);
    }
    !swaps.is_empty()
}

/// Where `old` and `new` part ways, as the stretch of each.
fn differences(old: &[String], new: &[String]) -> Vec<(Range<usize>, Range<usize>)> {
    let (n, m) = (old.len(), new.len());
    let mut longest = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            longest[i][j] = if old[i] == new[j] { longest[i + 1][j + 1] + 1 } else { longest[i + 1][j].max(longest[i][j + 1]) };
        }
    }
    let (mut out, mut i, mut j) = (Vec::new(), 0, 0);
    while i < n || j < m {
        let (from, at) = (i, j);
        while (i < n || j < m) && !(i < n && j < m && old[i] == new[j]) {
            if j == m || (i < n && longest[i + 1][j] >= longest[i][j + 1]) {
                i += 1;
            } else {
                j += 1;
            }
        }
        if (i, j) != (from, at) {
            out.push((from..i, at..j));
        }
        i += 1;
        j += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(heard: &str, hinted: &str, names: &[&str]) -> String {
        let quick = |t: &str| t.split(' ').enumerate().map(|(i, w)| Word { text: w.into(), start: i as f32 * 0.3 }).collect::<Vec<_>>();
        let mut words = quick(heard);
        swap_names(&mut words, &quick(hinted), &names.iter().map(|n| n.to_string()).collect::<Vec<_>>());
        text(&words)
    }

    #[test]
    fn only_names_come_from_the_second_hearing() {
        let names = ["Astra", "Robux", "T3 Code", "Blue Lantern"];
        for (heard, hinted, both) in [
            ("then also ask Ask six point three", "then also ask Astra six point three", "then also ask Astra six point three"),
            ("review Asher's map at the end.", "review Astra's map at the", "review Astra's map at the end."),
            ("pay with robots, or not", "pay with Robux or not", "pay with Robux, or not"),
            ("the T three code app", "the T3 Code app", "the T3 Code app"),
            // Words the second hearing lost or changed stay as first heard.
            ("I had so many paper cups. So we stop", "I had So we stop", "I had so many paper cups. So we stop"),
            ("the lighthouse is dark", "the light house is dark", "the lighthouse is dark"),
            // A name in place of a whole stretch is a mishearing of its own.
            ("a couple more cakes I wanted to make", "Astra make", "a couple more cakes I wanted to make"),
            ("so we go", "so Astra we go", "so we go"),
            ("ask Astra now", "ask Astra now", "ask Astra now"),
        ] {
            assert_eq!(named(heard, hinted, &names), both);
        }
    }

    /// One word per second from `from`.
    fn said(text: &str, from: f32) -> Vec<Word> {
        text.split(' ').enumerate().map(|(i, w)| Word { text: w.into(), start: from + i as f32 }).collect()
    }

    fn stitched(before: &str, after: &str, from: f32) -> String {
        let mut words = said(before, 0.0);
        let end = words.len() as f32;
        stitch(&mut words, said(after, from), from..end);
        text(&words)
    }

    #[test]
    fn a_pause_at_the_cut_does_not_end_the_sentence() {
        assert_eq!(
            stitched("Can you make some drawings of how. These", "make some drawings of how these boats would look?", 2.0),
            "Can you make some drawings of how these boats would look?"
        );
    }

    #[test]
    fn words_lost_at_the_cut_come_back() {
        let mut words = said("we need to test the", 0.0);
        let after = said("need to test the new build today.", 1.0);
        words.pop();
        stitch(&mut words, after, 1.0..5.0);
        assert_eq!(text(&words), "we need to test the new build today.");
    }

    #[test]
    fn the_same_word_said_twice_is_matched_by_its_time() {
        assert_eq!(stitched("no no no no no", "no no no yes", 2.0), "no no no no no yes");
    }

    #[test]
    fn quick_repeats_are_not_doubled() {
        let no = |t: f32| Word { text: "no,".into(), start: t };
        let mut words = vec![no(3.68), no(3.92), no(4.16)];
        stitch(&mut words, vec![no(3.68), no(3.92), no(4.16)], 0.0..8.0);
        assert_eq!(text(&words), "no, no, no,");
    }

    #[test]
    fn a_long_silence_does_not_move_the_meeting_point() {
        let mut words = said("can you make some drawings of how. These", 0.0);
        stitch(&mut words, said("make some drawings of how these", 2.0), 2.0..30.0);
        assert_eq!(text(&words), "can you make some drawings of how these");
    }

    #[test]
    fn an_acronym_is_not_half_changed() {
        assert_eq!(stitched("send it to us now", "it to US now ok", 1.0), "send it to US now ok");
    }

    #[test]
    fn the_capital_follows_the_text_that_is_kept() {
        assert_eq!(stitched("it is done. Then we", "Is done, then we ship", 1.0), "it is done. Then we ship");
        assert_eq!(stitched("it is done then we", "Done. Then we ship", 2.0), "it is done then we ship");
    }

    #[test]
    fn with_no_word_in_common_they_meet_in_the_middle() {
        assert_eq!(stitched("one two three four", "tree for five six", 2.0), "one two three for five six");
        assert_eq!(stitched("one two three. four", "tree for five", 2.0), "one two three for five", "and the false stop goes");
    }

    #[test]
    fn an_empty_side_is_left_alone() {
        let mut words = Vec::new();
        stitch(&mut words, said("hello there", 0.0), 0.0..0.0);
        assert_eq!(text(&words), "hello there");
        stitch(&mut words, Vec::new(), 2.0..2.0);
        assert_eq!(text(&words), "hello there");
    }

    #[test]
    fn tokens_become_words_only_when_they_spell_the_text() {
        let t = |s: &[&str]| s.iter().map(|t| t.to_string()).collect::<Vec<_>>();
        let got = words("Hello there.", &t(&[" Hel", "lo", " there", "."]), &[0.1, 0.2, 0.5, 0.9]);
        assert_eq!(got, vec![Word { text: "Hello".into(), start: 0.1 }, Word { text: "there.".into(), start: 0.5 }]);
        assert_eq!(words("Hi you", &t(&["\u{2581}Hi", "\u{2581}you"]), &[0.0, 0.4]).len(), 2);
        let price = words("it costs$5, ok", &t(&[" it", " costs", " ", "$", "5", " ,", " ok"]), &[0.0; 7]);
        assert_eq!(text(&price), "it costs $5, ok");
        assert!(words("Hello", &t(&[" Hel", "lo"]), &[0.1]).is_empty(), "a time is missing");
        assert!(words("Hello", &t(&[" Yellow"]), &[0.1]).is_empty(), "not the same text");
    }
}
