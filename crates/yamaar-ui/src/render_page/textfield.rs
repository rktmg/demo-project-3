//! A single-line text field: text, caret and the editing keys. No drawing, no focus (the page owns those).

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextField {
    text: String,
    /// Caret position in characters (0..=char count).
    caret: usize,
}

impl TextField {
    pub fn new(text: &str) -> TextField {
        let mut f = TextField::default();
        f.set(text);
        f
    }
    pub fn text(&self) -> &str {
        &self.text
    }
    pub fn caret(&self) -> usize {
        self.caret
    }
    pub fn chars(&self) -> usize {
        self.text.chars().count()
    }
    /// The text left of the caret (to place the caret when drawing).
    pub fn before_caret(&self) -> &str {
        &self.text[..self.byte_of(self.caret)]
    }
    fn byte_of(&self, chars: usize) -> usize {
        self.text
            .char_indices()
            .nth(chars)
            .map_or(self.text.len(), |(i, _)| i)
    }
    /// Replaces the whole text; the caret goes to the end.
    pub fn set(&mut self, text: &str) {
        self.text = text.to_string();
        self.caret = self.chars();
    }
    /// Inserts a printable character at the caret unless the field is full.
    pub fn insert(&mut self, c: char, max_chars: usize) -> bool {
        if c.is_control() || self.chars() >= max_chars {
            return false;
        }
        let at = self.byte_of(self.caret);
        self.text.insert(at, c);
        self.caret += 1;
        true
    }
    pub fn backspace(&mut self) -> bool {
        if self.caret == 0 {
            return false;
        }
        let at = self.byte_of(self.caret - 1);
        self.text.remove(at);
        self.caret -= 1;
        true
    }
    pub fn delete(&mut self) -> bool {
        if self.caret >= self.chars() {
            return false;
        }
        let at = self.byte_of(self.caret);
        self.text.remove(at);
        true
    }
    pub fn left(&mut self) {
        self.caret = self.caret.saturating_sub(1);
    }
    pub fn right(&mut self) {
        self.caret = (self.caret + 1).min(self.chars());
    }
    pub fn home(&mut self) {
        self.caret = 0;
    }
    pub fn end(&mut self) {
        self.caret = self.chars();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_inserts_at_the_caret() {
        let mut f = TextField::new("ac");
        f.left();
        assert!(f.insert('b', 10));
        assert_eq!((f.text(), f.caret()), ("abc", 2));
        assert_eq!(f.before_caret(), "ab");
    }

    #[test]
    fn backspace_and_delete_remove_around_the_caret() {
        let mut f = TextField::new("abc");
        f.home();
        assert!(!f.backspace());
        assert!(f.delete());
        assert_eq!(f.text(), "bc");
        f.end();
        assert!(f.backspace());
        assert_eq!((f.text(), f.caret()), ("b", 1));
        assert!(!f.delete());
    }

    #[test]
    fn multibyte_characters_count_as_one() {
        let mut f = TextField::new("a\u{00e9}");
        assert_eq!(f.chars(), 2);
        assert!(f.backspace());
        assert_eq!(f.text(), "a");
    }

    #[test]
    fn full_fields_and_control_characters_are_refused() {
        let mut f = TextField::new("ab");
        assert!(!f.insert('c', 2));
        assert!(!f.insert('\n', 10));
        assert_eq!(f.text(), "ab");
    }

    #[test]
    fn caret_stays_inside_the_text() {
        let mut f = TextField::new("ab");
        f.right();
        f.end();
        f.right();
        assert_eq!(f.caret(), 2);
        f.home();
        f.left();
        assert_eq!(f.caret(), 0);
    }
}
