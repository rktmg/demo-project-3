//! Saved colour themes (`.yamtheme` files): the data the Interface page keeps and the store that holds the files. The
//! UI works with `ThemeFile` and `ThemeStore`; the application supplies the store (it owns the folder, the file
//! format and the checks), as it does for the browser lists.

use crate::palette::ThemeColours;
use yamaar_gfx::Color;

/// One theme: the preset it sits on, the optional custom background and accent, the further colours, and high contrast.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThemeFile {
    /// The theme's name (the file name without `.yamtheme`). Empty for a theme that has not been named yet.
    pub name: String,
    pub preset: usize,
    pub background: Option<Color>,
    pub accent: Option<Color>,
    pub colours: ThemeColours,
    pub high_contrast: bool,
}

/// The saved themes. Every method is a whole operation: a failed one changes nothing and returns the message to show.
pub trait ThemeStore {
    /// The saved theme names, sorted.
    fn list(&self) -> Vec<String>;
    /// Writes the theme under its (cleaned) name and returns the name it was saved as.
    fn save(&self, theme: &ThemeFile) -> Result<String, String>;
    /// Reads and checks a saved theme.
    fn load(&self, name: &str) -> Result<ThemeFile, String>;
    /// Removes a saved theme.
    fn delete(&self, name: &str) -> Result<(), String>;
    /// Checks a theme file chosen by the user, copies it into the store, and returns the name it was saved as.
    fn import(&self, path: &str) -> Result<String, String>;
    /// Writes a theme to a file the user chose.
    fn export(&self, path: &str, theme: &ThemeFile) -> Result<(), String>;
}
