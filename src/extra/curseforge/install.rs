//! Installing content into a directory, without an instance.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use super::blocked::BlockedFile;
use super::client::CurseForge;
use super::downloads::find_downloaded;
use super::dto::{
    InstallParams, InstallResult, InstalledFile, Project, ProjectClass, ProjectFile, SkipReason,
    SkippedDependency,
};
use super::error::CurseForgeError;
use super::files::FileFilters;
use crate::core::disk::check_space;
use crate::core::download::temp_file;
use crate::core::safe_name;
use crate::core::version::install::sha1_file;
use crate::extra::content::free_name;

fn directory(class: Option<ProjectClass>, params: &InstallParams) -> Option<PathBuf> {
    if let Some(dir) = &params.install_dir {
        return Some(dir.clone());
    }
    let game = params.game_path.as_ref()?;
    Some(game.join(class?.directory()?))
}

impl InstallParams {
    fn filters(&self, class: Option<ProjectClass>) -> FileFilters {
        FileFilters {
            game_version: self.minecraft_version.clone(),
            // Other content does not depend on a loader
            loaders: match class {
                Some(ProjectClass::Mod) => self.loaders.clone(),
                _ => Vec::new(),
            },
            channel: self.channel,
        }
    }
}

pub(crate) fn copy_checked(
    from: &Path,
    dir: &Path,
    sha1: &str,
) -> Result<tempfile::TempPath, CurseForgeError> {
    let mut temp = temp_file(dir, false)?;
    std::io::copy(&mut std::fs::File::open(from)?, temp.as_file_mut())?;
    temp.as_file().sync_all()?;
    let temp = temp.into_temp_path();
    let actual = sha1_file(&temp).map_err(|e| std::io::Error::other(e.to_string()))?;
    if !actual.eq_ignore_ascii_case(sha1) {
        return Err(CurseForgeError::HashMismatch {
            expected: sha1.to_string(),
            actual,
        });
    }
    Ok(temp)
}

impl CurseForge {
    /// Installs the newest file of a project that fits, or the one numbered `file`. What
    /// only a browser may download is named in `blocked`, unless it is in `downloads`.
    pub async fn install(
        &self,
        project: &Project,
        file: Option<u32>,
        params: &InstallParams,
    ) -> Result<InstallResult, CurseForgeError> {
        let class = project.class();
        let Some(dir) = directory(class, params) else {
            if params.game_path.is_none() {
                return Err(CurseForgeError::InvalidArgument(
                    "either install_dir or game_path is required".into(),
                ));
            }
            let kind = class.map_or("this content", ProjectClass::as_str);
            return Err(CurseForgeError::UnsupportedContentType(format!(
                "{kind} requires an explicit install_dir"
            )));
        };
        let filters = params.filters(class);
        let file = match file {
            Some(id) => Some(self.file(project.id, id).await?),
            None => {
                let mut newest = self
                    .newest_files(std::slice::from_ref(project), &filters)
                    .await?;
                newest.remove(&project.id)
            }
        };
        let file = file.ok_or_else(|| {
            CurseForgeError::NoCompatibleFile(format!("{} for {}", project.slug, filters.wanted()))
        })?;
        let mut result = InstallResult::default();
        self.place(project, &file, &dir, params, &mut result)
            .await?;
        if params.install_required_dependencies {
            self.dependencies(project, file, params, &mut result)
                .await?;
        }
        Ok(result)
    }

    /// Level by level, so that each level is a few requests.
    async fn dependencies(
        &self,
        project: &Project,
        file: ProjectFile,
        params: &InstallParams,
        result: &mut InstallResult,
    ) -> Result<(), CurseForgeError> {
        let mut seen = HashSet::from([project.id]);
        let mut level = vec![file];
        while !level.is_empty() {
            let wanted: Vec<u32> = level
                .iter()
                .flat_map(|file| &file.dependencies)
                .filter(|dependency| dependency.is_required())
                .map(|dependency| dependency.mod_id)
                .filter(|id| seen.insert(*id))
                .collect();
            level = Vec::new();
            if wanted.is_empty() {
                break;
            }
            let projects = self.projects(&wanted).await?;
            let is_mod = |project: &Project| project.class() == Some(ProjectClass::Mod);
            let (mods, others): (Vec<_>, Vec<_>) = projects.iter().cloned().partition(is_mod);
            let filters = params.filters(Some(ProjectClass::Mod));
            let mut newest = self.newest_files(&mods, &filters).await?;
            newest.extend(self.newest_files(&others, &params.filters(None)).await?);
            for id in wanted {
                let found = projects.iter().find(|project| project.id == id);
                let mut skip = |reason| {
                    result.skipped.push(SkippedDependency {
                        project_id: id,
                        title: found.map(|p| p.name.clone()).unwrap_or_default(),
                        reason,
                    })
                };
                let Some(project) = found else {
                    skip(SkipReason::ProjectUnresolved);
                    continue;
                };
                let Some(dir) = directory(project.class(), params) else {
                    skip(SkipReason::UnsupportedContentType);
                    continue;
                };
                let Some(file) = newest.remove(&id) else {
                    skip(SkipReason::NoCompatibleFile);
                    continue;
                };
                self.place(project, &file, &dir, params, result).await?;
                level.push(file);
            }
        }
        Ok(())
    }

    async fn place(
        &self,
        project: &Project,
        file: &ProjectFile,
        dir: &Path,
        params: &InstallParams,
        result: &mut InstallResult,
    ) -> Result<(), CurseForgeError> {
        if !safe_name(&file.file_name) {
            return Err(CurseForgeError::InvalidResponse(format!(
                "unsafe file name {:?}",
                file.file_name
            )));
        }
        let wanted = BlockedFile::of(project, file)?;
        let mut installed = InstalledFile {
            path: dir.join(&file.file_name),
            bytes: file.file_length,
            sha1: wanted.sha1.clone(),
            project_id: project.id,
            file_id: file.id,
        };
        let is_there = sha1_file(&installed.path).is_ok_and(|sha1| sha1 == wanted.sha1);
        if is_there {
            result.installed.push(installed);
            return Ok(());
        }
        std::fs::create_dir_all(dir)?;
        check_space(dir, file.file_length)?;
        let temp = match (project.download_url(file), &params.downloads) {
            (Some(url), _) => {
                let (temp, bytes) = self.fetch(url, dir, &wanted.sha1).await?;
                installed.bytes = bytes;
                temp
            }
            (None, Some(downloads)) => {
                let found = find_downloaded(downloads, std::slice::from_ref(&wanted))?;
                match found.into_iter().next().flatten() {
                    Some(path) => copy_checked(&path, dir, &wanted.sha1)?,
                    None => return Ok(result.blocked.push(wanted)),
                }
            }
            (None, None) => return Ok(result.blocked.push(wanted)),
        };
        if params.overwrite {
            temp.persist(&installed.path).map_err(|e| e.error)?;
        } else {
            if installed.path.exists() {
                installed.path = free_name(&installed.path).ok_or_else(|| {
                    CurseForgeError::InvalidArgument(format!(
                        "could not resolve filename conflict for {}",
                        installed.path.display()
                    ))
                })?;
            }
            temp.persist_noclobber(&installed.path)
                .map_err(|e| e.error)?;
        }
        result.installed.push(installed);
        Ok(())
    }
}
