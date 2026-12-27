//! Updating and repairing the modpack of an instance.

mod apply;
#[cfg(feature = "curseforge")]
mod curseforge;
mod dto;
mod error;
mod follow;
mod online;
mod plan;
mod record;

pub use dto::{
    KeptFile, KeptReason, PackEvent, PackFileUpdate, PackPlan, PackRepairOptions, PackReport,
    PackStep, PackUpdateOptions, ReplacedFile, ReplacedReason,
};
pub use error::PackError;
#[cfg(feature = "curseforge")]
pub(super) use online::is_later;
pub use online::{PackUpdates, download_pack_version, find_pack_version};
pub use record::FileId;
#[cfg(feature = "curseforge")]
pub(super) use record::{Awaited, PackFile, Place};

use super::{InstanceError, Instances};

fn write(
    archive: &std::path::Path,
    dir: &std::path::Path,
    change: impl FnOnce(&mut record::Record),
) -> Result<(), InstanceError> {
    let write = || {
        let mut record = record::Archive::open(archive)?.record(archive)?;
        change(&mut record);
        record.write(dir)
    };
    write().map_err(|e| match e {
        PackError::Modrinth(e) => e.into(),
        PackError::Instance(e) => e,
        e => InstanceError::Pack(e.to_string()),
    })
}

pub(super) fn write_record(
    archive: &std::path::Path,
    skip: &[String],
    dir: &std::path::Path,
) -> Result<(), InstanceError> {
    write(archive, dir, |record| {
        record.skipped = skip.iter().cloned().collect();
    })
}

#[cfg(feature = "curseforge")]
pub(super) fn write_curseforge_record(
    archive: &std::path::Path,
    resolved: super::curseforge::Resolved,
    dir: &std::path::Path,
) -> Result<(), InstanceError> {
    write(archive, dir, |record| {
        record.files = resolved.files;
        let blocked = resolved.blocked.into_iter();
        record.awaited = blocked.filter_map(|(_, f)| Awaited::of(&f)).collect();
        record.forget_places();
    })
}

#[cfg(feature = "curseforge")]
pub(super) fn installed_print(name: &str, dir: &std::path::Path) -> Result<u32, PackError> {
    let (record, _) = record::Record::read(name, dir)?;
    let missing = || PackError::NotOnCurseForge(name.to_string());
    record.fingerprint.ok_or_else(missing)
}

impl Instances {
    /// The files of its modpack that the instance waits for, since only a browser may
    /// download them. They are had with [`Instances::plan_pack_repair`].
    pub fn awaited_files(&self, name: &str) -> Vec<FileId> {
        let record = self.get(name).ok();
        let record = record.and_then(|i| record::Record::read(name, &i.dir).ok());
        let awaited = record.map(|(record, _)| record.awaited).unwrap_or_default();
        awaited.into_iter().map(|one| one.id).collect()
    }
}
