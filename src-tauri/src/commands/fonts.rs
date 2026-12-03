//! The fonts installed on this computer, for Settings › Appearance's "any
//! installed font" pickers (interface and code).

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::Serialize;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FontFamily {
    pub name: String,
    /// Every face of it is fixed-width — a likely code font.
    pub monospaced: bool,
}

static FAMILIES: OnceLock<Vec<FontFamily>> = OnceLock::new();

/// Installed font families, by name, each once. Read from the system on first
/// use (a few hundred ms) and kept for the rest of the session.
#[tauri::command(async)]
pub fn list_fonts() -> Vec<FontFamily> {
    FAMILIES.get_or_init(load).clone()
}

fn load() -> Vec<FontFamily> {
    let mut db = fontdb::Database::new();
    db.load_system_fonts();
    families(db.faces().map(|f| {
        (
            f.families.first().map(|(n, _)| n.as_str()).unwrap_or(""),
            f.monospaced,
        )
    }))
}

/// One entry per family (named, and not one of macOS's hidden "." system
/// faces), monospaced when all of its faces are, sorted by name.
fn families<'a>(faces: impl Iterator<Item = (&'a str, bool)>) -> Vec<FontFamily> {
    let mut by_name: BTreeMap<String, (String, bool)> = BTreeMap::new();
    for (name, mono) in faces {
        let name = name.trim();
        if name.is_empty() || name.starts_with('.') {
            continue;
        }
        by_name
            .entry(name.to_lowercase())
            .and_modify(|(_, m)| *m &= mono)
            .or_insert((name.to_string(), mono));
    }
    by_name
        .into_values()
        .map(|(name, monospaced)| FontFamily { name, monospaced })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_entry_per_family_without_hidden_faces() {
        let got = families(
            [
                ("Menlo", true),
                ("Inter", false),
                ("menlo", true),
                (".SF NS", false),
                ("", false),
                ("Mixed", true),
                ("Mixed", false),
            ]
            .into_iter(),
        );
        let names: Vec<_> = got
            .iter()
            .map(|f| (f.name.as_str(), f.monospaced))
            .collect();
        assert_eq!(names, [("Inter", false), ("Menlo", true), ("Mixed", false)]);
    }
}
