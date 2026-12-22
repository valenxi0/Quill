//! Prompt lookup: guessing S1-mini's next tokens from the transcript it is
//! copying. A guess only saves time. The decoder checks every token against
//! the model and keeps the ones greedy decoding picks anyway.

/// Tokens that must match before the ones after them are proposed.
pub const MATCH: usize = 2;
/// Most tokens proposed at once.
pub const DRAFT: usize = 32;

/// What followed the latest place in `source` where the last `size` tokens
/// of `written` appear, up to `max` tokens. Empty when they appear nowhere.
pub fn draft<'a, T: PartialEq>(source: &'a [T], written: &[T], size: usize, max: usize) -> &'a [T] {
    if size == 0 || written.len() < size {
        return &[];
    }
    let last = &written[written.len() - size..];
    match source.windows(size).rposition(|w| w == last) {
        Some(at) => &source[at + size..source.len().min(at + size + max)],
        None => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(s: &str) -> Vec<&str> {
        s.split_whitespace().collect()
    }

    #[test]
    fn proposes_what_followed_the_last_words() {
        let source = words("so um we ship the build on friday if the tests pass");
        assert_eq!(draft(&source, &words("We ship the build"), 3, 4), words("on friday if the"));
        assert_eq!(draft(&source, &words("We ship the build"), 4, 4), words(""), "We is not we");
        assert_eq!(draft(&source, &words("if the tests"), 3, 32), words("pass"));
        assert_eq!(draft(&source, &words("the tests pass"), 3, 32), words(""), "nothing left to copy");
    }

    #[test]
    fn repeated_words_use_the_latest_place() {
        let source = words("open the door then open the window");
        assert_eq!(draft(&source, &words("open the"), 2, 1), words("window"));
    }

    #[test]
    fn too_little_written_proposes_nothing() {
        let source = words("a b c");
        assert_eq!(draft(&source, &words("a"), 2, 8), words(""));
        assert_eq!(draft(&source, &[], 0, 8), words(""));
        assert_eq!(draft(&[], &words("a b"), 2, 8), words(""));
    }
}
