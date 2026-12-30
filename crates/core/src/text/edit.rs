//! Turning text that was already typed into newer text with as few keys as possible.

#[derive(Debug, PartialEq, Eq)]
pub struct Edit {
    /// How many characters before the caret to delete.
    pub erase: usize,
    pub insert: String,
}

impl Edit {
    pub fn between(typed: &str, wanted: &str) -> Edit {
        let same: usize =
            typed.chars().zip(wanted.chars()).take_while(|(a, b)| a == b).map(|(a, _)| a.len_utf8()).sum();
        Edit { erase: typed[same..].chars().count(), insert: wanted[same..].into() }
    }

    pub fn is_empty(&self) -> bool {
        self.erase == 0 && self.insert.is_empty()
    }
}

/// Whether the end of `field` is still what was typed, so deleting it cannot touch the user's own text.
/// Apps differ in how they report spaces, so those are not compared.
pub fn still_there(field: &str, typed: &str, erase: usize) -> bool {
    let ends = |text: &str| text.chars().rev().filter(|c| !c.is_whitespace()).collect::<Vec<_>>();
    let removed: String = typed.chars().skip(typed.chars().count().saturating_sub(erase)).collect();
    let (field, removed) = (ends(field), ends(&removed));
    let compared = field.len().min(removed.len());
    (compared > 0 || removed.is_empty()) && field[..compared] == removed[..compared]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_only_the_end() {
        let edit = |a, b| Edit::between(a, b);
        assert_eq!(edit("", "Ask"), Edit { erase: 0, insert: "Ask".into() });
        assert_eq!(
            edit("Ask not what you", "Ask not what your country"),
            Edit { erase: 0, insert: "r country".into() }
        );
        assert_eq!(edit("для вас", "для нас."), Edit { erase: 3, insert: "нас.".into() });
        assert!(edit("same", "same").is_empty());
    }

    #[test]
    fn checks_before_deleting() {
        assert!(still_there("Dear Ann, I will be", "I will be", 2));
        assert!(still_there("I\u{a0}will be", "I will be", 9));
        assert!(!still_there("I will be there", "I will be", 2));
        assert!(!still_there("", "be", 2));
        assert!(still_there("anything", "be", 0));
    }
}
