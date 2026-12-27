//! Asking CurseForge for the files that a plan needs.

use std::path::{Path, PathBuf};

use super::dto::{KeptReason, PackPlan, PackRepairOptions, PackUpdateOptions};
use super::error::PackError;
use super::plan::Arrived;
use super::record::{Awaited, Numbered, PackFile, Place, Record};
use crate::extra::curseforge::BlockedFile;
use crate::extra::instances::Skipped;
use crate::extra::instances::curseforge::{Resolved, resolve};

/// Where a file may already be, maybe by another name.
fn folders(dir: &Path) -> Vec<PathBuf> {
    let names = ["mods", "resourcepacks", "shaderpacks", "datapacks"];
    let all = names.map(|name| dir.join(name));
    all.into_iter().filter(|dir| dir.is_dir()).collect()
}

fn gone(one: &Awaited) -> Skipped {
    Skipped::Gone {
        project: one.id.project,
        file: one.id.file,
    }
}

/// Fills in the files of `new`. A mod whose new file only a browser may download stays
/// as it was in `old`, and the new file is awaited.
pub(super) async fn fill_update(
    plan: &mut PackPlan,
    dir: &Path,
    numbered: &Numbered,
    old: &Record,
    new: &mut Record,
    options: &PackUpdateOptions,
) -> Result<(), PackError> {
    let client = options.curseforge.as_ref().ok_or(PackError::NeedsKey)?;
    plan.curseforge = Some(client.clone());
    let downloads = options.downloads.as_deref();
    let mut found = resolve(client, &numbered.files, downloads).await?;
    found.look_in(&folders(dir)).map_err(PackError::io(dir))?;
    plan.left_out = found.left_out;
    new.files.extend(found.files);
    for one in found.gone {
        let same = |file: &&PackFile| file.curseforge == Some(one.id);
        match old.files.iter().find(same) {
            Some(file) => new.files.push(PackFile {
                place: Place::Gone,
                ..file.clone()
            }),
            None => plan.left_out.push(gone(&one)),
        }
    }
    for (blocked, file) in found.blocked {
        // The player deleted or changed what was there
        if old
            .files
            .iter()
            .any(|old| old.curseforge == file.curseforge)
        {
            new.files.push(file);
            continue;
        }
        let project = file.project();
        let older = |old: &&PackFile| {
            let id = old.curseforge;
            let is_new = numbered.files.iter().any(|one| Some(one.id) == id);
            let is_taken = new.files.iter().any(|new| new.curseforge == id);
            old.project() == project && !is_new && !is_taken
        };
        let before = old.files.iter().find(older).cloned();
        new.awaited.extend(Awaited::of(&file).map(|one| Awaited {
            instead: before.as_ref().and_then(|b| Some(b.curseforge?.file)),
            ..one
        }));
        new.files.extend(before.map(|before| PackFile {
            place: Place::BrowserOnly,
            ..before
        }));
        plan.blocked.push(blocked);
    }
    Ok(())
}

/// Finds out where the files at `missing` and the awaited ones can be had. An awaited one
/// that can be had becomes a part of `record`, one that is gone is not awaited further.
pub(super) async fn fill_repair(
    plan: &mut PackPlan,
    dir: &Path,
    record: &mut Record,
    missing: &[String],
    options: &PackRepairOptions,
) -> Result<(Vec<Arrived>, Vec<(BlockedFile, String)>), PackError> {
    let (mut arrived, mut blocked) = (Vec::new(), Vec::new());
    let of_curseforge = record.fingerprint.is_some();
    let Some(client) = options.curseforge.as_ref().filter(|_| of_curseforge) else {
        return Ok((arrived, blocked));
    };
    plan.curseforge = Some(client.clone());
    let is_missing = |file: &&PackFile| missing.contains(&file.file.path);
    let files = record.files.iter().filter(is_missing);
    let wanted: Vec<Awaited> = files.filter_map(Awaited::of).collect();
    let downloads = options.downloads.as_deref();
    let mut found = resolve(client, &wanted, downloads).await?;
    // Those named by the player are the only ones to look at
    if options.files.is_empty() {
        // Apart: a new file can have the name of the old one
        let awaited = resolve(client, &record.awaited, downloads).await?;
        found.files.extend(awaited.files);
        found.blocked.extend(awaited.blocked);
        found.gone.extend(awaited.gone);
    }
    found.look_in(&folders(dir)).map_err(PackError::io(dir))?;
    let Resolved { files, gone, .. } = &mut found;
    for one in gone {
        let same = |file: &&mut PackFile| file.curseforge == Some(one.id);
        match record.files.iter_mut().find(same) {
            Some(file) => file.place = Place::Gone,
            None => {
                record.awaited.retain(|awaited| awaited.id != one.id);
                plan.left_out.push(self::gone(one));
            }
        }
    }
    let mut files = std::mem::take(files);
    for (file, packed) in found.blocked {
        blocked.push((file, packed.file.path.clone()));
        files.push(packed);
    }
    for file in files {
        let same = |old: &&mut PackFile| old.curseforge == file.curseforge;
        if let Some(known) = record.files.iter_mut().find(same) {
            known.file.downloads = file.file.downloads;
            known.place = file.place;
        } else if file.place != Place::BrowserOnly {
            let is_this = |one: &Awaited| Some(one.id) == file.curseforge;
            let instead = record.awaited.iter().find(|one| is_this(one));
            let instead = instead.and_then(|one| one.instead);
            record.awaited.retain(|one| !is_this(one));
            let is_old = |old: &PackFile| old.curseforge.is_some_and(|id| Some(id.file) == instead);
            let before = record.files.iter().position(is_old);
            arrived.push(Arrived {
                path: file.file.path.clone(),
                before: before.map(|at| record.files.remove(at)),
            });
            record.files.push(file);
        }
    }
    Ok((arrived, blocked))
}

/// Leaves in the plan those whose file the instance still lacks.
pub(super) fn still_blocked(
    plan: &mut PackPlan,
    record: &Record,
    blocked: Vec<(BlockedFile, String)>,
) {
    let lacks = |file: &BlockedFile, path: &str| {
        let awaited = |one: &Awaited| one.id.file == file.file_id;
        let kept =
            |kept: &super::KeptFile| kept.path == path && kept.reason == KeptReason::BrowserOnly;
        record.awaited.iter().any(awaited) || plan.kept.iter().any(kept)
    };
    let left = blocked.into_iter().filter(|(file, path)| lacks(file, path));
    plan.blocked = left.map(|(file, _)| file).collect();
}
