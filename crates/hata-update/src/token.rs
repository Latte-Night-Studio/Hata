//! The GitHub token: where it is looked for and how it is kept out of every message.

use std::fmt;
use std::path::{Path, PathBuf};

/// The environment variable that holds a token. It wins over the file.
pub const TOKEN_ENV: &str = "HATA_GITHUB_TOKEN";
/// The file in Hata's settings folder that holds a token.
pub const TOKEN_FILE: &str = "github-token";

/// A GitHub token. It prints as `***`, so it cannot reach a log or an error by accident.
#[derive(Clone, PartialEq, Eq)]
pub struct Token(String);

impl Token {
    /// A token from text; `None` when it is blank. Surrounding whitespace and a byte order mark
    /// (Notepad writes one) are not part of it.
    pub fn new(text: &str) -> Option<Self> {
        let text = text.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
        (!text.is_empty()).then(|| Token(text.to_owned()))
    }

    pub(crate) fn secret(&self) -> &str {
        &self.0
    }

    /// `text` with every occurrence of the token replaced by `***`.
    pub fn redact(&self, text: &str) -> String {
        text.replace(&self.0, "***")
    }
}

impl fmt::Debug for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Token(***)")
    }
}

/// The folder name under the system's settings and data folders.
fn folder() -> &'static str {
    if cfg!(any(windows, target_os = "macos")) {
        "Hata"
    } else {
        "hata"
    }
}

/// Hata's settings folder: `%APPDATA%\Hata`, `~/.config/hata`, `~/Library/Application Support/Hata`.
pub fn config_dir() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join(folder()))
}

/// Hata's data folder, where versions are installed: `%LOCALAPPDATA%\Hata`,
/// `~/.local/share/hata`, `~/Library/Application Support/Hata`.
pub fn data_dir() -> Option<PathBuf> {
    dirs::data_local_dir().map(|d| d.join(folder()))
}

/// The token from [`TOKEN_ENV`], else from the settings file; `None` when there is none.
pub fn find() -> Option<Token> {
    if let Some(token) = std::env::var(TOKEN_ENV).ok().and_then(|t| Token::new(&t)) {
        return Some(token);
    }
    find_in(&config_dir()?)
}

/// The token in the file [`TOKEN_FILE`] of `dir`. The file may be UTF-8 (with or without a byte
/// order mark) or UTF-16LE with a mark, as Windows editors save it.
pub fn find_in(dir: &Path) -> Option<Token> {
    let bytes = std::fs::read(dir.join(TOKEN_FILE)).ok()?;
    let text = match bytes.strip_prefix(&[0xFF, 0xFE]) {
        Some(utf16) => {
            let units: Vec<u16> = utf16
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&pair| u16::from_le_bytes(pair))
                .collect();
            String::from_utf16(&units).ok()?
        }
        None => String::from_utf8(bytes).ok()?,
    };
    Token::new(&text)
}

/// Keep a token in the settings file, readable by its owner only. Returns the file's path.
pub fn save(token: &Token) -> std::io::Result<PathBuf> {
    let dir = config_dir().ok_or_else(|| std::io::Error::other("no settings folder"))?;
    save_in(&dir, token)
}

/// Keep a token in the file [`TOKEN_FILE`] of `dir`. It is written to a new file made readable
/// by its owner only and then renamed over the old one, so an old file's looser permissions
/// never carry over and the token is never in a file others can read.
pub fn save_in(dir: &Path, token: &Token) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join(TOKEN_FILE);
    let partial = dir.join(format!("{TOKEN_FILE}.partial"));
    let _ = std::fs::remove_file(&partial);
    write_private(&partial, token.secret())?;
    std::fs::rename(&partial, &path)?;
    Ok(path)
}

#[cfg(unix)]
fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()
}

/// On Windows a new file under the user's profile is readable by that user only by default.
#[cfg(not(unix))]
fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()
}
