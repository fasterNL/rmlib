#[cfg(any(
    feature = "resman-mods",
    feature = "resman-resourcepacks",
    feature = "resman-shaders",
    feature = "resman-plugins"
))]
mod add;
#[cfg(any(
    feature = "resman-mods",
    feature = "resman-resourcepacks",
    feature = "resman-plugins"
))]
mod archive;
mod detect;
#[cfg(feature = "resman-mods")]
pub mod mods;
#[cfg(feature = "resman-plugins")]
pub mod plugins;
#[cfg(feature = "resman-resourcepacks")]
pub mod resourcepacks;
#[cfg(feature = "resman-screenshots")]
pub mod screenshots;
#[cfg(feature = "resman-servers")]
pub mod servers;
#[cfg(feature = "resman-shaders")]
pub mod shaders;
#[cfg(any(
    feature = "resman-mods",
    feature = "resman-resourcepacks",
    feature = "resman-plugins"
))]
mod toggle;
#[cfg(feature = "resman-worlds")]
pub mod worlds;

/// `None` for what Modrinth does not know.
#[cfg(all(
    feature = "modrinth",
    any(
        feature = "resman-mods",
        feature = "resman-resourcepacks",
        feature = "resman-shaders"
    )
))]
fn known<T>(answer: Result<T, crate::extra::modrinth::ModrinthError>) -> Result<Option<T>, String> {
    use crate::extra::modrinth::ModrinthError;

    match answer {
        Ok(found) => Ok(Some(found)),
        Err(ModrinthError::NotFound(_)) => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

#[cfg(feature = "resman-worlds")]
pub(crate) use detect::world_root;
pub use detect::{FileKind, detect};
