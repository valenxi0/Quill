//! Whether Windows' English dictionary knows a word.

use std::cell::OnceCell;

use windows::core::HSTRING;
use windows::Win32::Globalization::{ISpellChecker, ISpellCheckerFactory, SpellCheckerFactory};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};

thread_local! {
    static CHECKER: OnceCell<Option<ISpellChecker>> = const { OnceCell::new() };
}

fn checker() -> Option<ISpellChecker> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let factory: ISpellCheckerFactory = CoCreateInstance(&SpellCheckerFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        ["en-US", "en-GB"].iter().map(|l| HSTRING::from(*l)).find_map(|language| {
            let supported = factory.IsSupported(&language).is_ok_and(|b| b.as_bool());
            supported.then(|| factory.CreateSpellChecker(&language).ok()).flatten()
        })
    }
}

/// The checker belongs to the thread that made it, and making one is slow.
pub fn load_for_this_thread() {
    CHECKER.with(|c| {
        c.get_or_init(checker);
    });
}

/// Without an English dictionary every word counts as known, so sound
/// matching keeps to its strictest rule.
pub fn is_word(word: &str) -> bool {
    CHECKER.with(|c| {
        let Some(checker) = c.get_or_init(checker) else { return true };
        unsafe {
            let Ok(errors) = checker.Check(&HSTRING::from(word)) else { return true };
            let mut error = None;
            let _ = errors.Next(&mut error);
            error.is_none()
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_words_from_misspellings() {
        if CHECKER.with(|c| c.get_or_init(checker).is_none()) {
            eprintln!("SKIPPED: Windows has no English dictionary here");
            return;
        }
        assert!(is_word("dashboard") && is_word("Monday"));
        assert!(!is_word("graphina") && !is_word("Okonquo"));
    }
}
