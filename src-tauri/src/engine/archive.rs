//! The screenshot archive of the current settings.

use end_core::{Archive, DaySummary, Shot, Stats, paths};
use serde::Serialize;

use super::{Data, Engine, Result, lock};

#[derive(Serialize)]
pub struct ArchiveInfo {
    stats: Stats,
    archive_dir: String,
    default_archive_dir: String,
    log_path: String,
    version: &'static str,
}

impl Engine {
    /// Run `f` on the archive of the current settings, opening it when needed.
    pub(super) fn with_archive<T>(
        &self,
        f: impl FnOnce(&Archive) -> end_core::storage::Result<T>,
    ) -> Result<T> {
        let dir = self.settings()?.archive_path();
        let mut slot = lock(&self.inner.archive);
        if slot.as_ref().is_none_or(|(open, _)| *open != dir) {
            let archive = Archive::open(&dir).map_err(|e| {
                format!("The archive in {} could not be opened: {e}", dir.display())
            })?;
            *slot = Some((dir, archive));
        }
        f(&slot.as_ref().expect("opened above").1).map_err(|e| e.to_string())
    }

    pub fn list_days(&self) -> Result<Vec<DaySummary>> {
        self.with_archive(|a| a.days())
    }

    pub fn list_shots(&self, day: u32) -> Result<Vec<Shot>> {
        self.with_archive(|a| a.shots_for_day(day))
    }

    pub fn archive_info(&self) -> Result<ArchiveInfo> {
        Ok(ArchiveInfo {
            stats: self.with_archive(|a| a.stats())?,
            archive_dir: self
                .settings()?
                .archive_path()
                .to_string_lossy()
                .into_owned(),
            default_archive_dir: paths::default_archive_dir().to_string_lossy().into_owned(),
            log_path: paths::log_path().to_string_lossy().into_owned(),
            version: env!("CARGO_PKG_VERSION"),
        })
    }

    pub fn delete_shot(&self, id: i64) -> Result<bool> {
        let removed = self.with_archive(|a| a.delete(id))?;
        self.shot_removed(removed);
        Ok(removed)
    }

    /// The frontend could not load an image: drop the entry if its file is really gone.
    pub fn report_missing(&self, id: i64) -> Result<bool> {
        let removed = self.with_archive(|a| a.remove_if_missing(id))?;
        self.shot_removed(removed);
        Ok(removed)
    }

    fn shot_removed(&self, removed: bool) {
        if removed {
            self.data_changed(&[Data::Screenshots]);
        }
    }

    pub fn open_archive_folder(&self) -> Result<()> {
        std::process::Command::new("explorer")
            .arg(self.settings()?.archive_path())
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    /// The thumbnail (`thumb`) or image (`image`) of a screenshot.
    pub fn shot_bytes(&self, kind: &str, id: i64) -> Option<Vec<u8>> {
        match kind {
            "thumb" => self.with_archive(|a| a.thumb(id)).ok()?,
            "image" => {
                // Resolve the path under the lock, read the file outside it.
                let file = self
                    .with_archive(|a| Ok(a.get(id)?.map(|s| a.abs(&s.path))))
                    .ok()??;
                std::fs::read(file).ok()
            }
            _ => None,
        }
    }
}
