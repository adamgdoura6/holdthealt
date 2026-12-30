//! Spacing between a dictation and whatever is already before the caret.
//! Rules ported from TinyDictate (GPL-3.0), Sources/Continuation.swift.

/// `text`, with a leading space if the character before the caret calls for one.
pub fn after(before_caret: &str, text: &str) -> String {
    let (Some(previous), Some(first)) = (before_caret.chars().last(), text.chars().next()) else {
        return text.into();
    };
    let space = !first.is_whitespace()
        && !",.?!;:)]}،؛؟।۔".contains(first)
        && wide_script(previous, first).unwrap_or_else(|| {
            previous.is_alphanumeric() || indic(previous) || ".,;:!?…)]}\"”’»،؛؟۔".contains(previous)
        });
    if space { format!(" {text}") } else { text.into() }
}

/// Words here often end in a sign that is not a letter to Unicode. Includes the full stop `।`.
fn indic(c: char) -> bool {
    matches!(c, '\u{900}'..='\u{DFF}')
}

/// Whether to put a space next to a script that is written without them; `None` if neither side is.
pub(super) fn wide_script(previous: char, first: char) -> Option<bool> {
    let punctuation = |c: char| matches!(c as u32, 0x3000..=0x303F | 0xFF00..=0xFFEF);
    let han = |c: char| matches!(c as u32, 0x4E00..=0x9FFF | 0x3400..=0x4DBF);
    // Thai, Lao, Burmese and Khmer.
    let southeast = |c: char| matches!(c as u32, 0x0E00..=0x0EFF | 0x1000..=0x109F | 0x1780..=0x17FF);
    let spaceless = |c: char| han(c) || southeast(c) || matches!(c as u32, 0x3040..=0x30FF | 0x31F0..=0x31FF);
    let latin = |c: char| c.is_ascii_alphabetic();
    let none = punctuation(previous)
        || punctuation(first)
        || (spaceless(previous) && spaceless(first))
        || (han(previous) && latin(first))
        || (latin(previous) && han(first));
    none.then_some(false)
}

#[cfg(test)]
mod tests {
    use super::after;

    #[test]
    fn spaces() {
        for (before, text, want) in [
            ("", "Hi", "Hi"),
            ("word", "next", " next"),
            ("word ", "next", "next"),
            ("line\n", "Next", "Next"),
            ("(", "aside", "aside"),
            ("word", ", then", ", then"),
            ("好", "吗", "吗"),
            ("ไทย", "ครับ", "ครับ"),
            ("தமிழ்", "மொழி", " மொழி"),
            ("سلام،", "دنیا", " دنیا"),
        ] {
            assert_eq!(after(before, text), want, "{before:?} + {text:?}");
        }
    }
}
