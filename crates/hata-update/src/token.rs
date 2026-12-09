//! The GitHub token: where it is looked for and how it is kept out of every message.

use std::fmt;
use std::path::PathBuf;

/// The environment variable that holds a token. It wins over the file.
pub const TOKEN_ENV: &str = "HATA_GITHUB_TOKEN";
/// The file in Hata's settings folder that holds a token.
pub const TOKEN_FILE: &str = "github-token";

/// A GitHub token. It prints as `***`, so it cannot reach a log or an error by accident.
#[derive(Clone, PartialEq, Eq)]
pub struct Token(String);

impl Token {
    /// A token from text; `None` when it is blank.
    pub fn new(text: &str) -> Option<Self> {
        let text = text.trim();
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
    let path = config_dir()?.join(TOKEN_FILE);
    std::fs::read_to_string(path)
        .ok()
        .and_then(|t| Token::new(&t))
}

/// Keep a token in the settings file, readable by its owner only. Returns the file's path.
pub fn save(token: &Token) -> std::io::Result<PathBuf> {
    let dir = config_dir().ok_or_else(|| std::io::Error::other("no settings folder"))?;
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(TOKEN_FILE);
    write_private(&path, token.secret())?;
    Ok(path)
}

#[cfg(unix)]
fn write_private(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(text.as_bytes())
}

/// On Windows a file under the user's profile is readable by that user only by default.
#[cfg(not(unix))]
fn write_private(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    std::fs::write(path, text)
}
