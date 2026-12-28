use super::{
    dto::ShaderInfo,
    error::ShaderError,
    info::info_from_path,
    source::{FallbackPolicy, Priority, Source},
};
use std::path::Path;
pub async fn info_priority(
    path: &Path,
    priority: &Priority,
    fallback: &FallbackPolicy,
) -> Result<Option<ShaderInfo>, ShaderError> {
    for source in priority.sources() {
        match source {
            Source::Local => {
                if let Ok(i) = info_from_path(path) {
                    return Ok(Some(i));
                }
            }
            Source::Modrinth => match try_modrinth(path).await {
                Ok(Some(i)) => return Ok(Some(i)),
                Err(e) if !priority.sources().contains(&Source::Local) => {
                    return Err(ShaderError::Modrinth(e));
                }
                _ => {}
            },
        }
    }
    match fallback {
        FallbackPolicy::Skip => Ok(None),
        FallbackPolicy::Placeholder => Ok(Some(info_from_path(path)?)),
    }
}
#[cfg(feature = "modrinth")]
async fn try_modrinth(path: &Path) -> Result<Option<ShaderInfo>, String> {
    use crate::extra::modrinth::{self as mr, error::known};

    if !path.is_file() {
        return Ok(None);
    }
    let Ok(hash) = mr::hash::sha1_file(path) else {
        return Ok(None);
    };
    let p = known(mr::project::get_project_by_hash(&hash).await);
    let Some(p) = p.map_err(|e| e.to_string())? else {
        return Ok(None);
    };
    let mut i = info_from_path(path).map_err(|e| e.to_string())?;
    i.id = Some(p.slug);
    i.description = Some(p.description);
    Ok(Some(i))
}
#[cfg(not(feature = "modrinth"))]
async fn try_modrinth(_path: &Path) -> Result<Option<ShaderInfo>, String> {
    Ok(None)
}
