//! Finds vocabulary terms the recognizer spelled its own way, by comparing
//! how words sound: "Okonquo" for Okonkwo, "graphina" for Grafana.
//!
//! Spelling is turned into rough English sounds with letter rules, the same
//! for both sides, so the comparison only has to be right about differences.
//! A wrong replacement is worse than a missed one: a word the dictionary
//! knows is never replaced on its own, and several known words together
//! only when they sound almost exactly like the term.

use super::tokens::Token;

/// Cost per sound of the term, up to which a stretch with a word the
/// dictionary doesn't know counts as the term.
const UNKNOWN_WORD: f32 = 0.2;
/// The same for terms of five sounds or fewer, which other names come close
/// to: Astra is not Astro.
const UNKNOWN_WORD_SHORT: f32 = 0.08;
/// The limit for a stretch of two or more words it does know.
const KNOWN_WORDS: f32 = 0.06;
/// Terms with fewer sounds are too easy to mistake for something else.
const MIN_SOUNDS: usize = 4;
/// Two terms this close to each other are a guess, so neither is used.
const TOO_CLOSE: f32 = 0.04;
/// Longest stretch compared with a one-word term.
const EXTRA_WORDS: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sound {
    // Vowels, by where they are made.
    I,
    E,
    A,
    O,
    U,
    /// An unstressed or unclear vowel.
    Schwa,
    P,
    B,
    T,
    D,
    K,
    G,
    F,
    V,
    S,
    Z,
    Sh,
    Zh,
    Ch,
    J,
    Th,
    M,
    N,
    L,
    R,
    W,
    Y,
    H,
}

use Sound::*;

fn is_vowel(s: Sound) -> bool {
    matches!(s, I | E | A | O | U | Schwa)
}

/// Cost of hearing one sound as another: 0 same, 1 unrelated.
fn swap(a: Sound, b: Sound) -> f32 {
    if a == b {
        return 0.0;
    }
    if is_vowel(a) && is_vowel(b) {
        return if a == Schwa || b == Schwa {
            0.2
        } else if matches!((a, b), (I, E) | (E, I) | (A, O) | (O, A) | (O, U) | (U, O) | (A, E) | (E, A)) {
            0.3
        } else {
            0.5
        };
    }
    let pair = |x, y| (a, b) == (x, y) || (a, b) == (y, x);
    if pair(P, B) || pair(T, D) || pair(K, G) || pair(F, V) || pair(S, Z) || pair(Sh, Zh) || pair(Ch, J) || pair(Zh, J) {
        0.3
    } else if pair(M, N) || pair(S, Sh) || pair(Z, Zh) || pair(Sh, Ch) || pair(V, W) || pair(V, B) || pair(Th, T) || pair(Th, D) || pair(Th, F) || pair(Y, I) || pair(W, U) {
        0.5
    } else {
        1.0
    }
}

/// Cost of a sound that is there on one side only.
fn gap(s: Sound) -> f32 {
    match s {
        Schwa => 0.3,
        H | Y | W => 0.5,
        s if is_vowel(s) => 0.5,
        _ => 1.0,
    }
}

fn distance(a: &[Sound], b: &[Sound]) -> f32 {
    let mut prev: Vec<f32> = std::iter::once(0.0).chain(b.iter().scan(0.0, |t, s| Some({ *t += gap(*s); *t }))).collect();
    for x in a {
        let mut cur = vec![prev[0] + gap(*x)];
        for (j, y) in b.iter().enumerate() {
            cur.push((prev[j] + swap(*x, *y)).min(prev[j + 1] + gap(*x)).min(cur[j] + gap(*y)));
        }
        prev = cur;
    }
    prev[b.len()]
}

/// Spellings read left to right, longest first: letters, where they apply,
/// and their sounds.
#[derive(Clone, Copy, PartialEq)]
enum At {
    Any,
    Start,
    End,
}

const RULES: &[(&str, At, &[Sound])] = &[
    ("tion", At::Any, &[Sh, Schwa, N]),
    ("sion", At::Any, &[Zh, Schwa, N]),
    ("eigh", At::Any, &[E]),
    ("ough", At::Any, &[O]),
    ("augh", At::Any, &[O]),
    ("tch", At::Any, &[Ch]),
    ("sch", At::Any, &[Sh]),
    ("chr", At::Any, &[K, R]),
    ("igh", At::Any, &[A, I]),
    ("dge", At::Any, &[J]),
    ("que", At::End, &[K]),
    ("eau", At::Any, &[O]),
    ("ps", At::Start, &[S]),
    ("kn", At::Start, &[N]),
    ("wr", At::Start, &[R]),
    ("gn", At::Start, &[N]),
    ("gh", At::Start, &[G]),
    ("rh", At::Start, &[R]),
    ("es", At::End, &[Z]),
    ("ed", At::End, &[D]),
    ("le", At::End, &[Schwa, L]),
    ("re", At::End, &[Schwa, R]),
    ("ch", At::Any, &[Ch]),
    ("sh", At::Any, &[Sh]),
    ("th", At::Any, &[Th]),
    ("ph", At::Any, &[F]),
    ("gh", At::Any, &[]),
    ("wh", At::Any, &[W]),
    ("ck", At::Any, &[K]),
    ("qu", At::Any, &[K, W]),
    ("ng", At::Any, &[N, G]),
    ("dz", At::Any, &[J]),
    ("tz", At::Any, &[T, S]),
    ("ee", At::Any, &[I]),
    ("ea", At::Any, &[I]),
    ("ie", At::End, &[I]),
    ("ey", At::End, &[I]),
    ("ai", At::Any, &[E]),
    ("ay", At::Any, &[E]),
    ("ei", At::Any, &[E]),
    ("ey", At::Any, &[E]),
    ("oo", At::Any, &[U]),
    ("ou", At::Any, &[A, U]),
    ("ow", At::Any, &[O]),
    ("oa", At::Any, &[O]),
    ("oi", At::Any, &[O, I]),
    ("oy", At::Any, &[O, I]),
    ("ew", At::Any, &[U]),
    ("ue", At::End, &[U]),
    ("au", At::Any, &[O]),
    ("aw", At::Any, &[O]),
    ("er", At::Any, &[Schwa, R]),
    ("ir", At::Any, &[Schwa, R]),
    ("ur", At::Any, &[Schwa, R]),
    ("a", At::End, &[Schwa]),
    ("y", At::Start, &[Y]),
];

/// Lowercase ASCII letters only, common accents folded.
fn letters(word: &str) -> Vec<char> {
    word.chars()
        .flat_map(char::to_lowercase)
        .filter_map(|c| match c {
            'a'..='z' => Some(c),
            'à'..='å' | 'ā' | 'ą' => Some('a'),
            'è'..='ë' | 'ē' | 'ę' => Some('e'),
            'ì'..='ï' | 'ī' => Some('i'),
            'ò'..='ö' | 'ø' | 'ō' => Some('o'),
            'ù'..='ü' | 'ū' => Some('u'),
            'ç' | 'ć' | 'č' => Some('c'),
            'ñ' | 'ń' => Some('n'),
            'ł' => Some('l'),
            'ś' | 'š' => Some('s'),
            'ź' | 'ż' | 'ž' => Some('z'),
            _ => None,
        })
        .collect()
}

fn sounds_of_word(word: &str) -> Vec<Sound> {
    let l = letters(word);
    let mut out: Vec<Sound> = Vec::new();
    let mut i = 0;
    let vowel = |c: char| "aeiouy".contains(c);
    while i < l.len() {
        let rule = RULES.iter().find(|(spelling, at, _)| {
            let n = spelling.len();
            l[i..].iter().take(n).copied().eq(spelling.chars())
                && match at {
                    At::Any => true,
                    At::Start => i == 0,
                    At::End => i + n == l.len() && i > 0 && (*spelling != "ed" && *spelling != "es" || l.len() > 4),
                }
        });
        let (used, sounds): (usize, &[Sound]) = match rule {
            Some((spelling, _, sounds)) => (spelling.len(), sounds),
            None => {
                let next = l.get(i + 1).copied();
                let soft = matches!(next, Some('e' | 'i' | 'y'));
                // A closing e is silent after a consonant: "base", "pine".
                let silent_e = l[i] == 'e' && i + 1 == l.len() && i > 1 && !vowel(l[i - 1]);
                (1, match l[i] {
                    'e' if silent_e => &[],
                    'a' => &[A],
                    'e' => &[E],
                    'i' | 'y' => &[I],
                    'o' => &[O],
                    'u' => &[U],
                    'b' => &[B],
                    'c' if soft => &[S],
                    'c' | 'k' | 'q' => &[K],
                    'd' => &[D],
                    'f' => &[F],
                    'g' if soft && i > 0 => &[J],
                    'g' => &[G],
                    'h' => &[H],
                    'j' => &[J],
                    'l' => &[L],
                    'm' => &[M],
                    'n' => &[N],
                    'p' => &[P],
                    'r' => &[R],
                    's' if i > 0 && i + 1 == l.len() && !"ptkfs".contains(l[i - 1]) => &[Z],
                    's' => &[S],
                    't' => &[T],
                    'v' => &[V],
                    'w' => &[W],
                    'x' if i == 0 => &[Z],
                    'x' => &[K, S],
                    _ => &[Z],
                })
            }
        };
        for s in sounds {
            // A doubled letter is one sound.
            if out.last() != Some(s) {
                out.push(*s);
            }
        }
        i += used;
    }
    out
}

fn sounds<'a>(words: impl IntoIterator<Item = &'a str>) -> Vec<Sound> {
    let mut out: Vec<Sound> = Vec::new();
    for w in words {
        for s in sounds_of_word(w) {
            if out.last() != Some(&s) {
                out.push(s);
            }
        }
    }
    out
}

/// "GPT", "k8s": said letter by letter, so spelling says nothing about sound.
fn is_spelled_out(word: &str) -> bool {
    word.chars().any(|c| c.is_ascii_digit()) || (word.chars().count() > 1 && !word.chars().any(char::is_lowercase))
}

/// "Okonquo's" is Okonquo with an ending to keep.
pub fn split_possessive(core: &str) -> (&str, &str) {
    match core.len().checked_sub(2).filter(|&at| core.is_char_boundary(at)) {
        Some(at) if core.ends_with("'s") => core.split_at(at),
        _ => match core.strip_suffix("’s") {
            Some(stem) => core.split_at(stem.len()),
            None => (core, ""),
        },
    }
}

/// A term ready to compare.
pub struct Term {
    sounds: Vec<Sound>,
    words: usize,
}

impl Term {
    /// `None` when the phrase is too short or not said as words.
    pub fn new(phrase: &str) -> Option<Self> {
        let words: Vec<&str> = phrase.split(|c: char| !c.is_alphanumeric() && c != '\'').filter(|w| !w.is_empty()).collect();
        if words.is_empty() || words.iter().any(|w| is_spelled_out(w)) || phrase.chars().any(|c| c.is_alphabetic() && letters(&c.to_string()).is_empty()) {
            return None;
        }
        let sounds = sounds(words.iter().copied());
        let consonants = sounds.iter().filter(|s| !is_vowel(**s)).count();
        (sounds.len() >= MIN_SOUNDS && consonants >= 2).then_some(Self { sounds, words: words.len() })
    }
}

/// A stretch of tokens that sounds like a term.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Heard {
    pub end: usize,
    pub term: usize,
    /// Cost per sound; 0 is the same sounds.
    pub score: f32,
}

/// The term the words from `start` on sound like, if one does clearly
/// enough. `is_word` says whether the dictionary knows a word.
pub fn heard_at(tokens: &[Token], start: usize, terms: &[Option<Term>], is_word: &dyn Fn(&str) -> bool) -> Option<Heard> {
    let longest = terms.iter().flatten().map(|t| t.words + EXTRA_WORDS).max()?;
    let mut best: Option<Heard> = None;
    let mut runner_up = f32::INFINITY;
    for end in start + 1..=(start + longest).min(tokens.len()) {
        let last = &tokens[end - 1];
        // Punctuation or a line break inside a stretch parts it.
        let parted = end - 1 > start && (!last.lead.is_empty() || !tokens[end - 2].trail.is_empty() || last.sep.contains('\n'));
        let (stem, ending) = split_possessive(&last.core);
        if parted || stem.is_empty() || is_spelled_out(stem) {
            break;
        }
        let words = || tokens[start..end - 1].iter().map(|t| t.core.as_str()).chain([stem]);
        let heard = sounds(words());
        let Some(first) = heard.first() else { break };
        let mut known: Option<bool> = None;
        for (ti, term) in terms.iter().enumerate() {
            let Some(term) = term.as_ref().filter(|t| end - start <= t.words + EXTRA_WORDS) else { continue };
            let size = term.sounds.len() as f32;
            let limit = match term.sounds.len() {
                0..=5 => UNKNOWN_WORD_SHORT,
                6 => (UNKNOWN_WORD + UNKNOWN_WORD_SHORT) / 2.0,
                _ => UNKNOWN_WORD,
            };
            // Too long or short to fit, whatever the sounds are.
            if (heard.len() as f32 - size).abs() * 0.3 > limit * size {
                continue;
            }
            // How a name starts is rarely misheard.
            if swap(*first, term.sounds[0]) > 0.5 {
                continue;
            }
            let score = distance(&heard, &term.sounds) / size;
            if score > limit {
                continue;
            }
            let known = *known.get_or_insert_with(|| words().all(is_word));
            if known && (end - start == 1 || score > KNOWN_WORDS) {
                continue;
            }
            match &best {
                Some(b) if score >= b.score => {
                    if b.term != ti {
                        runner_up = runner_up.min(score);
                    }
                }
                _ => {
                    if let Some(b) = best.filter(|b| b.term != ti) {
                        runner_up = runner_up.min(b.score);
                    }
                    best = Some(Heard { end, term: ti, score });
                }
            }
        }
        if !ending.is_empty() {
            break;
        }
    }
    best.filter(|b| runner_up - b.score >= TOO_CLOSE)
}
