//! The app's own words, Vietnamese or English.
use std::sync::atomic::{AtomicBool, Ordering};

static ENGLISH: AtomicBool = AtomicBool::new(false);

pub fn english() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

pub fn set_english(on: bool) {
    ENGLISH.store(on, Ordering::Relaxed);
}

pub fn t(vietnamese: &'static str, english_words: &'static str) -> &'static str {
    if english() { english_words } else { vietnamese }
}
