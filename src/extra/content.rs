//! What installing from Modrinth and CurseForge has in common.

use std::path::{Path, PathBuf};

/// The first of `name (1).jar`, `name (2).jar` and so on that is not there.
pub(super) fn free_name(path: &Path) -> Option<PathBuf> {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".to_string());
    let ext = path
        .extension()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    (1..1000)
        .map(|i| {
            if ext.is_empty() {
                path.with_file_name(format!("{stem} ({i})"))
            } else {
                path.with_file_name(format!("{stem} ({i}).{ext}"))
            }
        })
        .find(|candidate| !candidate.exists())
}

/// The version number or file name without the names of the loaders.
pub(super) fn release(name: &str) -> Vec<String> {
    name.to_lowercase()
        .replace("quilt", " ")
        .replace("fabric", " ")
        // Loaders of plugins
        .replace("paper", " ")
        .replace("spigot", " ")
        .replace("bukkit", " ")
        .replace("purpur", " ")
        .replace("folia", " ")
        .split(|c: char| !c.is_alphanumeric())
        .filter(|part| !part.is_empty())
        .map(str::to_string)
        .collect()
}
