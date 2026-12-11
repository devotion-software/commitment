//! User-created themes stored as JSON at `~/.config/commitment/themes/<name>.json`.
//!
//! A theme is a base built-in theme (`extends`) plus a map of CSS custom-property
//! overrides (`variables`). The frontend applies it by setting `data-theme` to the
//! base and writing each variable inline on the document root, so a theme file is
//! fully self-describing and portable (it shares Rowmance's token vocabulary).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};

/// Lightweight theme descriptor for listing (no variables).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ThemeMeta {
    pub name: String,
    pub extends: String,
}

/// A complete user theme: name, the base it extends, and its variable overrides.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThemeData {
    pub name: String,
    pub extends: String,
    pub variables: HashMap<String, String>,
}

/// The `~/.config/commitment/themes` directory (not created here — writes create it).
fn themes_dir() -> Result<PathBuf, AppError> {
    let base = dirs::config_dir()
        .or_else(dirs::home_dir)
        .ok_or_else(|| AppError::new("NO_CONFIG_DIR", "cannot determine config directory"))?;
    Ok(base.join("commitment").join("themes"))
}

/// The file for theme `name` in `dir`. Every path goes through here, so a
/// name that would leave the directory (`../../x`) is refused for every
/// command, reads and deletes included.
fn theme_path(dir: &Path, name: &str) -> AppResult<PathBuf> {
    validate_name(name)?;
    Ok(dir.join(format!("{name}.json")))
}

/// Reject names that would escape the themes directory or produce odd files.
fn validate_name(name: &str) -> AppResult<()> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(AppError::new("INVALID_NAME", "theme name cannot be empty"));
    }
    if trimmed.contains(['/', '\\', '\0']) || trimmed.contains("..") {
        return Err(AppError::new(
            "INVALID_NAME",
            "theme name cannot contain path separators",
        ));
    }
    Ok(())
}

// ── Directory-parameterised helpers (public within the crate for tests) ─────────

pub(crate) fn list_in_dir(dir: &Path) -> AppResult<Vec<ThemeMeta>> {
    if !dir.exists() {
        return Ok(vec![]);
    }
    let mut metas = Vec::new();
    for entry in std::fs::read_dir(dir).map_err(|e| AppError::new("IO_ERROR", e.to_string()))? {
        let entry = entry.map_err(|e| AppError::new("IO_ERROR", e.to_string()))?;
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let Ok(raw) = std::fs::read_to_string(&path) else {
            continue;
        };
        // Skip files that aren't valid theme JSON rather than failing the whole list.
        if let Ok(data) = serde_json::from_str::<ThemeData>(&raw) {
            metas.push(ThemeMeta {
                name: data.name,
                extends: data.extends,
            });
        }
    }
    metas.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(metas)
}

pub(crate) fn read_in_dir(dir: &Path, name: &str) -> AppResult<ThemeData> {
    let path = theme_path(dir, name)?;
    let raw =
        std::fs::read_to_string(&path).map_err(|e| AppError::new("IO_ERROR", e.to_string()))?;
    serde_json::from_str(&raw).map_err(|e| AppError::new("SERIALISATION_ERROR", e.to_string()))
}

pub(crate) fn write_in_dir(dir: &Path, name: &str, data: &ThemeData) -> AppResult<()> {
    let path = theme_path(dir, name)?;
    std::fs::create_dir_all(dir).map_err(|e| AppError::new("IO_ERROR", e.to_string()))?;
    let json = serde_json::to_string_pretty(data)
        .map_err(|e| AppError::new("SERIALISATION_ERROR", e.to_string()))?;
    std::fs::write(&path, json).map_err(|e| AppError::new("IO_ERROR", e.to_string()))
}

pub(crate) fn delete_in_dir(dir: &Path, name: &str) -> AppResult<()> {
    let path = theme_path(dir, name)?;
    if path.exists() {
        std::fs::remove_file(&path).map_err(|e| AppError::new("IO_ERROR", e.to_string()))?;
    }
    Ok(())
}

// ── Public Tauri commands ───────────────────────────────────────────────────────

/// Open a user theme's JSON file in the default editor.
#[tauri::command(async)]
pub fn themes_open(name: String) -> AppResult<()> {
    let path = theme_path(&themes_dir()?, &name)?;
    if !path.exists() {
        return Err(AppError::new(
            "NOT_FOUND",
            format!("theme \"{name}\" not found"),
        ));
    }
    tauri_plugin_opener::open_path(path.to_string_lossy().to_string(), None::<&str>)
        .map_err(|e| AppError::new("OPEN_FAILED", e.to_string()))
}

/// List all user themes (metadata only), sorted by name.
#[tauri::command(async)]
pub fn themes_list() -> AppResult<Vec<ThemeMeta>> {
    list_in_dir(&themes_dir()?)
}

/// Read a single theme's full data.
#[tauri::command(async)]
pub fn themes_read(name: String) -> AppResult<ThemeData> {
    read_in_dir(&themes_dir()?, &name)
}

/// Create or overwrite a theme.
#[tauri::command(async)]
pub fn themes_write(name: String, data: ThemeData) -> AppResult<()> {
    write_in_dir(&themes_dir()?, &name, &data)
}

/// Delete a theme (no-op if it doesn't exist).
#[tauri::command(async)]
pub fn themes_delete(name: String) -> AppResult<()> {
    delete_in_dir(&themes_dir()?, &name)
}

/// Rename a theme, returning its new metadata. The old file is removed.
#[tauri::command(async)]
pub fn themes_rename(old_name: String, new_name: String) -> AppResult<ThemeMeta> {
    validate_name(&new_name)?;
    let dir = themes_dir()?;
    let mut data = read_in_dir(&dir, &old_name)?;
    data.name = new_name.clone();
    write_in_dir(&dir, &new_name, &data)?;
    if old_name != new_name {
        delete_in_dir(&dir, &old_name)?;
    }
    Ok(ThemeMeta {
        name: new_name,
        extends: data.extends,
    })
}

/// Copy an existing theme under a new name. If `source` isn't a user theme it's
/// treated as a built-in base and the copy starts with no overrides.
#[tauri::command(async)]
pub fn themes_duplicate(source: String, new_name: String) -> AppResult<ThemeMeta> {
    validate_name(&new_name)?;
    let dir = themes_dir()?;
    let mut data = read_in_dir(&dir, &source).unwrap_or_else(|_| ThemeData {
        name: source.clone(),
        extends: source.clone(),
        variables: HashMap::new(),
    });
    data.name = new_name.clone();
    write_in_dir(&dir, &new_name, &data)?;
    Ok(ThemeMeta {
        name: new_name,
        extends: data.extends,
    })
}

/// Write a theme's JSON to an arbitrary path (for sharing/export).
#[tauri::command(async)]
pub fn themes_export(name: String, file_path: String) -> AppResult<()> {
    let data = read_in_dir(&themes_dir()?, &name)?;
    let json = serde_json::to_string_pretty(&data)
        .map_err(|e| AppError::new("SERIALISATION_ERROR", e.to_string()))?;
    std::fs::write(&file_path, json).map_err(|e| AppError::new("IO_ERROR", e.to_string()))
}

/// Import a theme JSON file into the themes directory, returning its metadata.
#[tauri::command(async)]
pub fn themes_import(file_path: String) -> AppResult<ThemeMeta> {
    let raw = std::fs::read_to_string(&file_path)
        .map_err(|e| AppError::new("IO_ERROR", e.to_string()))?;
    let data: ThemeData = serde_json::from_str(&raw)
        .map_err(|e| AppError::new("SERIALISATION_ERROR", e.to_string()))?;
    let dir = themes_dir()?;
    write_in_dir(&dir, &data.name, &data)?;
    Ok(ThemeMeta {
        name: data.name,
        extends: data.extends,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_theme(name: &str, extends: &str) -> ThemeData {
        ThemeData {
            name: name.to_owned(),
            extends: extends.to_owned(),
            variables: HashMap::new(),
        }
    }

    fn seed(dir: &Path, name: &str, extends: &str) {
        write_in_dir(dir, name, &make_theme(name, extends)).unwrap();
    }

    #[test]
    fn list_returns_empty_when_dir_absent() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("themes");
        assert_eq!(list_in_dir(&dir).unwrap(), vec![]);
    }

    #[test]
    fn write_then_read_roundtrip() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("themes");
        let mut vars = HashMap::new();
        vars.insert("--color-accent".to_owned(), "#ff0000".to_owned());
        let data = ThemeData {
            name: "my-theme".to_owned(),
            extends: "dark".to_owned(),
            variables: vars,
        };
        write_in_dir(&dir, "my-theme", &data).unwrap();
        let read_back = read_in_dir(&dir, "my-theme").unwrap();
        assert_eq!(read_back.name, "my-theme");
        assert_eq!(read_back.extends, "dark");
        assert_eq!(
            read_back.variables.get("--color-accent").unwrap(),
            "#ff0000"
        );
    }

    #[test]
    fn list_returns_all_themes_sorted() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("themes");
        seed(&dir, "zebra", "light");
        seed(&dir, "aardvark", "dark");
        let metas = list_in_dir(&dir).unwrap();
        assert_eq!(metas.len(), 2);
        assert_eq!(metas[0].name, "aardvark");
        assert_eq!(metas[1].name, "zebra");
    }

    #[test]
    fn list_ignores_non_json_and_invalid_files() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("themes");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("readme.txt"), "ignore me").unwrap();
        std::fs::write(dir.join("broken.json"), "{ not valid").unwrap();
        seed(&dir, "valid", "dark");
        let metas = list_in_dir(&dir).unwrap();
        assert_eq!(metas.len(), 1);
        assert_eq!(metas[0].name, "valid");
    }

    #[test]
    fn delete_removes_theme_file() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("themes");
        seed(&dir, "to-delete", "dark");
        assert_eq!(list_in_dir(&dir).unwrap().len(), 1);
        delete_in_dir(&dir, "to-delete").unwrap();
        assert_eq!(list_in_dir(&dir).unwrap().len(), 0);
    }

    #[test]
    fn delete_nonexistent_theme_is_ok() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("themes");
        assert!(delete_in_dir(&dir, "ghost").is_ok());
    }

    #[test]
    fn rename_moves_file_and_updates_name() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("themes");
        seed(&dir, "old", "light");
        let mut data = read_in_dir(&dir, "old").unwrap();
        data.name = "new".to_owned();
        write_in_dir(&dir, "new", &data).unwrap();
        delete_in_dir(&dir, "old").unwrap();
        assert!(read_in_dir(&dir, "old").is_err());
        assert_eq!(read_in_dir(&dir, "new").unwrap().name, "new");
    }

    #[test]
    fn write_rejects_path_traversal_names() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("themes");
        assert!(write_in_dir(&dir, "../evil", &make_theme("../evil", "dark")).is_err());
        assert!(write_in_dir(&dir, "a/b", &make_theme("a/b", "dark")).is_err());
        assert!(write_in_dir(&dir, "  ", &make_theme("  ", "dark")).is_err());
    }

    #[test]
    fn read_and_delete_refuse_names_outside_the_themes_dir() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("themes");
        std::fs::create_dir_all(&dir).unwrap();
        // A .json file next to the themes directory, not in it.
        let outside = tmp.path().join("package.json");
        std::fs::write(&outside, r#"{"name":"x","extends":"dark"}"#).unwrap();

        assert!(read_in_dir(&dir, "../package").is_err());
        assert!(delete_in_dir(&dir, "../package").is_err());
        assert!(outside.exists(), "the file outside was left alone");
    }
}
