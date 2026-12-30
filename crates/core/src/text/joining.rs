//! Back-to-back dictations read as one text: a space between them, and capitals that follow the
//! sentence. Rules ported from TinyDictate (GPL-3.0), Sources/Continuation.swift.
use super::spacing::wide_script;

/// `next`, adjusted to follow `previous`.
pub fn join(previous: &str, next: &str) -> String {
    let joined = set_first_case(next, ends_sentence(previous));
    match (previous.chars().last(), joined.chars().next()) {
        (Some(p), Some(f)) if needs_space(p, f) => format!(" {joined}"),
        _ => joined,
    }
}

fn needs_space(previous: char, first: char) -> bool {
    let closed = previous.is_whitespace()
        || first.is_whitespace()
        || "([{“".contains(previous)
        || ",.?!;:)]}”،؛؟।۔".contains(first);
    !closed && wide_script(previous, first).unwrap_or(true)
}

fn ends_sentence(text: &str) -> bool {
    text.trim_end()
        .trim_end_matches(['\'', '"', '”', '’', ')', ']', '}', '）', '】', '」', '』', '》'])
        .ends_with(['.', '?', '!', '。', '？', '！', '；', '：', '։'])
}

fn set_first_case(text: &str, sentence_start: bool) -> String {
    let Some((at, letter)) = text.char_indices().find(|(_, c)| c.is_alphabetic()) else {
        return text.into();
    };
    let (head, tail) = (&text[..at], &text[at + letter.len_utf8()..]);
    // Georgian has capitals in Unicode, but sentences do not start with them.
    let georgian = matches!(letter, 'ა'..='ჿ');
    if sentence_start && letter.is_lowercase() && !georgian {
        format!("{head}{}{tail}", letter.to_uppercase())
    } else if !sentence_start && letter.is_uppercase() && starts_clause(&text[at..]) {
        format!("{head}{}{tail}", letter.to_lowercase())
    } else {
        text.into()
    }
}

/// Words that carry on an open sentence. Names and acronyms keep their capitals.
const CLAUSE_WORDS: &[&str] = &[
    "a", "an", "and", "as", "because", "but", "for", "if", "nor", "or", "so", "the", "then", "though", "to", "when",
    "while", "yet", //
    "alors", "avec", "car", "comme", "dans", "donc", "ensuite", "et", "lorsque", "mais", "ni", "ou", "où", "parce",
    "pour", "puis", "puisque", "quand", "que", "qui", "sans", "si", "sinon", "sur", "un", "une",
];
const ELIDED_WORDS: &[&str] = &["qu", "lorsqu", "puisqu", "jusqu"];

fn starts_clause(text: &str) -> bool {
    let word: String = text.chars().take_while(|c| c.is_alphabetic() || matches!(c, '\'' | '’')).collect();
    if word.chars().skip(1).any(char::is_uppercase) {
        return false;
    }
    let word = word.to_lowercase();
    match word.split_once(['\'', '’']) {
        Some((stem, _)) => ELIDED_WORDS.contains(&stem),
        None => CLAUSE_WORDS.contains(&word.as_str()),
    }
}

#[cfg(test)]
mod tests {
    use super::join;

    #[test]
    fn joins() {
        for (previous, next, want) in [
            ("Hello.", "how are you", " How are you"),
            ("He said \"no.\"", "then left", " Then left"),
            ("I went home", "And slept.", " and slept."),
            ("I met", "Anna there", " Anna there"),
            ("the", "OR gate", " OR gate"),
            ("je crois", "Qu'il vient", " qu'il vient"),
            ("wait", ", what", ", what"),
            ("你好", "吗", "吗"),
            ("კი.", "არა", " არა"),
        ] {
            assert_eq!(join(previous, next), want, "{previous:?} + {next:?}");
        }
    }
}
