//! Finding where the speaker corrected themselves. S1-mini resolves "on
//! Tuesday, no, Wednesday" well in a short text and often leaves both in a
//! long one, so the pipeline gives it these places on their own first.

use std::ops::Range;

use super::guard::{correction, figure, literal, words, Word, DANGLING};

/// How many words apart a phrase said twice still reads as a restart.
const REACH: usize = 6;

/// Cues besides the ones a dropped clause needs.
const MORE_CUES: &[&[&str]] = &[&["or", "rather"], &["hold", "on"], &["correction"]];

/// Little words that come twice in a row when one phrase replaces another:
/// "the red the blue button". Not "to": "to go to" is ordinary.
const FRAMES: &[&str] = &["a", "an", "the", "my", "your", "on", "in", "at", "for", "with"];

pub(super) const JOINS: &[&str] = &["and", "or", "but", "nor", "than", "then"];

/// What a list of numbers can be a list of.
const NUMBERED: &[&str] = &["number", "numbers", "option", "options", "version", "versions", "level", "levels"];

/// "Make these one numbers one, two, three": a list begun again to say first
/// what it lists. S1-mini keeps both.
fn list_begun_again(said: &[Word], i: usize) -> bool {
    let [first, label, again, rest @ ..] = &said[i..] else { return false };
    let next = rest.iter().find(|w| !JOINS.contains(&w.plain.as_str()));
    let plain = |w: &Word| w.text.chars().all(char::is_alphanumeric);
    let more = next.zip(figure(&first.plain)).is_some_and(|(w, _)| figure(&w.plain).is_some() && w.plain != first.plain);
    more && first.plain == again.plain && NUMBERED.contains(&label.plain.as_str()) && plain(first) && plain(label)
}

/// Words of the correction cue at `i`, 0 for none.

pub(super) fn cue(said: &[Word], i: usize) -> usize {
    let plain: Vec<String> = said[i..].iter().take(8).map(|w| w.plain.clone()).collect();
    // "You know what I mean?"
    if i > 0 && said[i - 1].plain == "what" {
        return 0;
    }
    let more = MORE_CUES.iter().filter(|c| plain.len() >= c.len() && c.iter().zip(&plain).all(|(a, b)| a == b)).map(|c| c.len()).max();
    correction(&plain).0.max(more.unwrap_or(0))
}

/// Nothing between the words `i` and `j` joins them into a list.
pub(super) fn unjoined(said: &[Word], i: usize, j: usize) -> bool {
    said[i..j].iter().all(|w| !w.text.ends_with([',', ';', ':', '.', '!', '?'])) && !said[i + 1..j].iter().any(|w| JOINS.contains(&w.plain.as_str()))
}

fn said_twice(said: &[Word]) -> bool {
    (0..said.len()).any(|i| {
        (i + 2..said.len().min(i + 1 + REACH)).any(|j| {
            let pair = j + 1 < said.len() && said[i + 1].plain == said[j + 1].plain;
            said[i].plain == said[j].plain && unjoined(said, i, j) && (pair || (j == i + 2 && FRAMES.contains(&said[i].plain.as_str())))
        })
    })
}

fn sentences(text: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut chars = text.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        let end = at + c.len_utf8();
        if ".!?".contains(c) && chars.peek().is_none_or(|(_, n)| n.is_whitespace()) {
            out.push(start..end);
            start = end;
        }
    }
    if !text[start..].trim().is_empty() {
        out.push(start..text.len());
    }
    out
}

/// The stretches of `text`, in whole sentences, where the speaker may have
/// corrected themselves. Empty when that is all of it.
pub fn suspects(text: &str) -> Vec<Range<usize>> {
    let sentences = sentences(text);
    let mut found: Vec<Range<usize>> = Vec::new();
    for (n, range) in sentences.iter().enumerate() {
        let said = words(&text[range.clone()]);
        let opening = if said.is_empty() { 0 } else { cue(&said, 0) };
        // "Ten coins, make that twenty."
        let make_that = |i: usize| said[i].plain == "make" && said.get(i + 1).is_some_and(|w| w.plain == "that");
        let inside = (1..said.len()).any(|i| cue(&said, i) > 0 || make_that(i));
        if opening == 0 && !inside && !said_twice(&said) {
            continue;
        }
        // A sentence that opens with a cue corrects the one before it, and a
        // bare "Scratch that." makes way for the one after.
        let back = opening > 0 || (inside && said[0].plain == "or");
        let from = if back { n.saturating_sub(1) } else { n };
        let to = if opening == said.len() { (n + 1).min(sentences.len() - 1) } else { n };
        match found.last_mut() {
            Some(last) if from < last.end => last.end = last.end.max(to + 1),
            _ => found.push(from..to + 1),
        }
    }
    if found.iter().any(|f| f.len() == sentences.len()) {
        return Vec::new();
    }
    found.into_iter().map(|f| sentences[f.start].start..sentences[f.end - 1].end).collect()
}

/// "Can you open the can you close the window" as "Can you close the window":
/// a phrase of two words or more begun again right after a word that can't
/// end one. S1-mini tends to keep the wrong half of these. Also a list begun
/// again.
pub fn drop_broken_starts(text: &str) -> String {
    let mut out = text.to_string();
    for _ in 0..REACH {
        let said = words(&out);
        let base = out.as_ptr() as usize;
        let broken = (0..said.len()).find_map(|i| {
            if list_begun_again(&said, i) {
                return Some((said[i].text.as_ptr() as usize - base, said[i + 1].text.as_ptr() as usize - base));
            }
            (i + 3..said.len().saturating_sub(1).min(i + 1 + REACH)).find_map(|j| {
                let again = said[i].plain == said[j].plain && said[i + 1].plain == said[j + 1].plain;
                // "The more you play the more you earn" repeats from "the".
                let whole = i == 0 || said[i - 1].plain != said[j - 1].plain;
                (again && whole && unjoined(&said, i, j) && DANGLING.contains(&said[j - 1].plain.as_str()) && !literal(&said, j - 1)).then(|| {
                    (said[i].text.as_ptr() as usize - base, said[j].text.as_ptr() as usize - base)
                })
            })
        });
        let Some((from, to)) = broken else { break };
        let capital = out[from..].starts_with(char::is_uppercase);
        let rest = if capital { super::layout::capitalize(&out[to..]) } else { out[to..].to_string() };
        out = format!("{}{rest}", &out[..from]);
    }
    out
}

/// What S1-mini may write for something said another way.
const SPELLED_OUT: &[&str] = &["going", "to", "want", "have", "has", "got", "them", "because", "kind", "of", "is", "are", "not", "will", "would", "am"];

/// `cleaned` says less than `said` and nothing else. The look at a sentence
/// alone is for taking words back; on a rambling one S1-mini also invents
/// quotes and words, such as "L'okay" for "L C".
pub fn only_takes_back(said: &str, cleaned: &str) -> bool {
    let quotes = |s: &str| s.chars().filter(|c| "\"“”".contains(*c)).count();
    let (before, after) = (words(said), words(cleaned));
    let known = |w: &Word| {
        let figures = w.plain.starts_with(|c: char| c.is_ascii_digit());
        // "Pre-existing" for "pre existing", "can't" for "cannot".
        let parts = |p: &str| before.iter().any(|b| b.plain == p) || SPELLED_OUT.contains(&p);
        figures || parts(&w.plain) || w.text.split(['-', '\'', '’']).map(|p| p.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase()).any(|p| p.len() > 2 && parts(&p))
    };
    quotes(cleaned) <= quotes(said) && after.len() < before.len() && after.iter().all(known)
}

/// `cleaned` without the capitals S1-mini gave ordinary words inside a
/// sentence, as in "the Bookmark One". The speech model already writes names
/// with a capital, so a word heard in lowercase is rarely one.
pub fn undo_title_case(said: &str, cleaned: &str) -> String {
    let core = |w: &str| w.trim_matches(|c: char| !c.is_alphanumeric()).to_string();
    let heard: std::collections::HashSet<String> = said.split_whitespace().map(core).collect();
    let mut out = String::with_capacity(cleaned.len());
    let mut starts = true;
    for piece in cleaned.split_inclusive(char::is_whitespace) {
        let word = core(piece);
        let title = word.starts_with(char::is_uppercase) && !word.chars().skip(1).any(char::is_uppercase);
        let pronoun = word == "I" || word.starts_with("I'") || word.starts_with("I’");
        starts |= piece.starts_with(['"', '“', '(']);
        // "Juno" elsewhere says that "Juno's" is a name.
        let name = heard.contains(word.trim_end_matches("'s").trim_end_matches("’s"));
        if title && !pronoun && !starts && !heard.contains(&word) && !name && heard.contains(&word.to_lowercase()) {
            out.push_str(&piece.replacen(&word, &word.to_lowercase(), 1));
        } else {
            out.push_str(piece);
        }
        starts = (starts && word.is_empty()) || piece.ends_with('\n') || piece.trim_end().ends_with(['.', '!', '?', ':', '"', '”']);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_case_is_undone() {
        let said = "What's the bookmark one? I like the say the search one, not the GitHub one. ask Maria.";
        assert_eq!(
            undo_title_case(said, "What's the Bookmark One? I like the Search One, not the GitHub one. Ask Maria."),
            "What's the bookmark one? I like the search one, not the GitHub one. Ask Maria."
        );
        assert_eq!(undo_title_case("Opus and Juno looks better. Match a little more of juno's.", "Opus and Juno look better. Match a little more of Juno's."), "Opus and Juno look better. Match a little more of Juno's.");
        for kept in ["They said, \"Hey, I'm here\" and left.", "Buy:\n- Milk\n- Eggs", "So I think I'm done."] {
            assert_eq!(undo_title_case(&kept.to_lowercase(), kept), kept);
        }
    }

    #[test]
    fn a_look_alone_may_only_take_words_back() {
        assert!(only_takes_back("We should meet on Tuesday, no, Wednesday.", "We should meet on Wednesday."));
        assert!(only_takes_back("I'm gonna I'm gonna send 'em the file", "I'm going to send them the file."));
        assert!(only_takes_back("Meet at five, sorry, six thirty.", "Meet at 6:30."));
        assert!(!only_takes_back("by the time he's like going to attack he's like the player moved", "By the time, he's like, \"Going to attack.\" The player moved."));
        assert!(!only_takes_back("which is the um well the whole L C name, but Nova is Nova Boats is it", "Which is the whole L'okay name, but Nova Boats is it."));
        assert!(!only_takes_back("But let sam I mean I should do all the hard work", "But let me do all the hard work."));
        assert!(!only_takes_back("The page looks good", "The page looks good."), "nothing taken back");
    }

    fn found(text: &str) -> Vec<&str> {
        suspects(text).into_iter().map(|r| text[r].trim()).collect()
    }

    #[test]
    fn finds_where_a_correction_may_be() {
        assert_eq!(found("It looks good. Meet on Tuesday, no, Wednesday. Bye."), ["Meet on Tuesday, no, Wednesday."]);
        assert_eq!(found("It looks good. Send it to Maria. Sorry, Daniel. Bye."), ["Send it to Maria. Sorry, Daniel."]);
        assert_eq!(found("It looks good. Use the free one. Scratch that. Use the paid one. Bye."), ["Use the free one. Scratch that. Use the paid one."]);
        assert_eq!(found("Hi. It's at five EST. Or PST, sorry. Bye."), ["It's at five EST. Or PST, sorry."]);
        assert_eq!(found("Hi. Make the red the blue button bigger."), ["Make the red the blue button bigger."]);
        assert_eq!(found("Hi. Put it on the left on the right side."), ["Put it on the left on the right side."]);
    }

    #[test]
    fn ordinary_speech_is_not_suspect() {
        for text in [
            "Hi. I want to go to the store. Bye.",
            "Hi. It's too long, you know what I mean? Bye.",
            "Hi. I like the red, the blue and the green. Bye.",
            "Hi. The top of the screen is empty. Bye.",
            "Meet on Tuesday, no, Wednesday.",
        ] {
            assert!(suspects(text).is_empty(), "{text}: {:?}", found(text));
        }
    }

    #[test]
    fn broken_starts_go() {
        assert_eq!(drop_broken_starts("Can you open the can you close the window?"), "Can you close the window?");
        assert_eq!(drop_broken_starts("Okay. We should add a we should remove the bar."), "Okay. We should remove the bar.");
        for text in ["The more you play the more you earn.", "I want to wake I want to wait.", "It's in the box and in the bag.", "Do it for the team, for the win.", "Type the letter A the letter B.", "Write the word the the word an."] {
            assert_eq!(drop_broken_starts(text), text);
        }
    }

    #[test]
    fn a_list_begun_again_loses_its_first_number() {
        assert_eq!(
            drop_broken_starts("Let's just make these one numbers one, two, three, or thirteen."),
            "Let's just make these numbers one, two, three, or thirteen."
        );
        assert_eq!(drop_broken_starts("Call them two options two and three."), "Call them options two and three.");
        for text in [
            "Go one by one, two at a time.", "Make these one size, one color.", "We have two options, two of them bad.",
            "It takes two weeks two three weeks tops.", "We have two options two people like.", "Give me one number one last time.",
        ] {
            assert_eq!(drop_broken_starts(text), text);
        }
    }
}
