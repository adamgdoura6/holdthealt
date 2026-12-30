//! The user's own words: a plain text file with one term per line.
const LONGEST: usize = 40;
/// tinyasr is given a limited number of hints per dictation; the newest lines win.
const HINTS: usize = 32;

pub const TEMPLATE: &str = "# Names and words HoldTheAlt should recognise, one per line.\r\n\
# Save this file and the next dictation uses it.\r\n";

pub fn hints(file: &str) -> Vec<String> {
    let mut terms: Vec<String> = Vec::new();
    for line in file.trim_start_matches('\u{feff}').lines().rev() {
        let term = line.trim();
        let skip = term.is_empty() || term.starts_with('#') || term.chars().count() > LONGEST;
        if skip || terms.iter().any(|t| t.to_lowercase() == term.to_lowercase()) {
            continue;
        }
        terms.push(term.into());
        if terms.len() == HINTS {
            break;
        }
    }
    terms
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_terms() {
        assert!(hints(TEMPLATE).is_empty());
        let long = "x".repeat(41);
        assert_eq!(
            hints(&format!("\u{feff}# note\r\nXcode\r\n\r\n  Hetzner \r\n{long}\r\nxcode")),
            ["xcode", "Hetzner"]
        );
        let many: String = (0..50).map(|i| format!("term{i}\n")).collect();
        assert_eq!(hints(&many).len(), HINTS);
        assert_eq!(hints(&many)[0], "term49");
    }
}
