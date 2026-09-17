//! Custom theme loading from `~/.config/commitment/themes/`.

use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::error::{AppError, AppResult};

/// A user-provided theme: its name (file stem) and full CSS content.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomTheme {
    pub name: String,
    pub css: String,
}

/// The `~/.config/commitment/themes` directory (created if missing).
fn themes_dir() -> Result<PathBuf, AppError> {
    let base = dirs::config_dir()
        .or_else(dirs::home_dir)
        .ok_or_else(|| AppError::new("NO_CONFIG_DIR", "cannot determine config directory"))?;
    let dir = base.join("commitment").join("themes");
    std::fs::create_dir_all(&dir).map_err(|e| AppError::new("IO_ERROR", e.to_string()))?;
    Ok(dir)
}

/// Read all `*.css` theme files from a directory into `CustomTheme`s.
fn read_themes_from(dir: &Path) -> Vec<CustomTheme> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("css") {
            continue;
        }
        let Some(name) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if let Ok(css) = std::fs::read_to_string(&path) {
            out.push(CustomTheme {
                name: name.to_string(),
                css,
            });
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// List all user custom themes.
#[tauri::command]
pub fn list_custom_themes() -> AppResult<Vec<CustomTheme>> {
    Ok(read_themes_from(&themes_dir()?))
}

/// Return the themes directory path (so the UI can point the user at it).
#[tauri::command]
pub fn themes_directory() -> AppResult<String> {
    Ok(themes_dir()?.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_css_files_only() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("ocean.css"), ":root { --x: 1; }").unwrap();
        std::fs::write(tmp.path().join("notes.txt"), "ignore me").unwrap();
        std::fs::write(tmp.path().join("sunset.css"), ":root { --y: 2; }").unwrap();

        let themes = read_themes_from(tmp.path());
        assert_eq!(themes.len(), 2);
        // Sorted by name.
        assert_eq!(themes[0].name, "ocean");
        assert_eq!(themes[1].name, "sunset");
        assert!(themes[0].css.contains("--x"));
    }

    #[test]
    fn missing_dir_yields_empty() {
        let missing = Path::new("/no/such/themes/dir");
        assert!(read_themes_from(missing).is_empty());
    }
}
