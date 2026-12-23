// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Exclusive staging and no-clobber atomic publication for study artifacts.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

/// An exclusively created directory removed automatically unless published.
pub struct StagedDirectory {
    path: PathBuf,
    published: bool,
}

impl StagedDirectory {
    /// Creates a hidden sibling staging directory without replacing stale work.
    #[expect(
        clippy::create_dir,
        reason = "exclusive single-directory creation is the staging ownership boundary"
    )]
    pub fn create(target: &Path) -> io::Result<Self> {
        let path = temporary_sibling(target, "directory")?;
        fs::create_dir(&path)?;
        Ok(Self {
            path,
            published: false,
        })
    }

    /// Returns the private directory into which the complete bundle is written.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Atomically publishes the staged directory and refuses an existing target.
    pub fn publish(mut self, target: &Path) -> io::Result<()> {
        rename_noreplace(&self.path, target)?;
        self.published = true;
        Ok(())
    }
}

impl Drop for StagedDirectory {
    fn drop(&mut self) {
        if !self.published {
            drop(fs::remove_dir_all(&self.path));
        }
    }
}

struct StagedFile {
    path: PathBuf,
    file: Option<File>,
    published: bool,
}

impl StagedFile {
    fn create(target: &Path) -> io::Result<Self> {
        let path = temporary_sibling(target, "file")?;
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)?;
        Ok(Self {
            path,
            file: Some(file),
            published: false,
        })
    }

    fn write_all(&mut self, bytes: &[u8]) -> io::Result<()> {
        let Some(file) = self.file.as_mut() else {
            return Err(io::Error::other("staging file is already closed"));
        };
        file.write_all(bytes)
    }

    fn publish(mut self, target: &Path) -> io::Result<()> {
        let Some(file) = self.file.take() else {
            return Err(io::Error::other("staging file is already closed"));
        };
        file.sync_all()?;
        drop(file);
        rename_noreplace(&self.path, target)?;
        self.published = true;
        Ok(())
    }
}

impl Drop for StagedFile {
    fn drop(&mut self) {
        if !self.published {
            drop(fs::remove_file(&self.path));
        }
    }
}

/// Writes one complete file through exclusive staging and atomic publication.
pub fn write_file_atomically(target: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut staging = StagedFile::create(target)?;
    staging.write_all(bytes)?;
    staging.publish(target)
}

fn temporary_sibling(target: &Path, kind: &str) -> io::Result<PathBuf> {
    let name = target
        .file_name()
        .and_then(std::ffi::OsStr::to_str)
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "artifact target must have a UTF-8 final component",
            )
        })?;
    Ok(target.with_file_name(format!(".{name}.selector-study-{kind}-{}", std::process::id())))
}

#[cfg(any(target_vendor = "apple", target_os = "linux"))]
fn rename_noreplace(source: &Path, target: &Path) -> io::Result<()> {
    rustix::fs::renameat_with(
        rustix::fs::CWD,
        source,
        rustix::fs::CWD,
        target,
        rustix::fs::RenameFlags::NOREPLACE,
    )
    .map_err(io::Error::from)
}

#[cfg(not(any(target_vendor = "apple", target_os = "linux")))]
fn rename_noreplace(source: &Path, target: &Path) -> io::Result<()> {
    if target.try_exists()? {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "artifact target already exists",
        ));
    }
    fs::rename(source, target)
}

#[cfg(test)]
mod tests {
    #![expect(
        clippy::panic_in_result_fn,
        reason = "filesystem tests use Result for setup while assertions retain precise failures"
    )]

    use std::error::Error;
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::{StagedDirectory, write_file_atomically};

    static NEXT_DIRECTORY: AtomicU64 = AtomicU64::new(0);

    struct TestDirectory(std::path::PathBuf);

    impl TestDirectory {
        #[expect(
            clippy::create_dir,
            reason = "each test claims one process-and-counter-qualified scratch directory"
        )]
        fn create() -> Result<Self, Box<dyn Error>> {
            let counter = NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "constraint-solver-selector-study-publication-{}-{counter}",
                std::process::id()
            ));
            std::fs::create_dir(&path)?;
            Ok(Self(path))
        }

        fn join(&self, name: &str) -> std::path::PathBuf {
            self.0.join(name)
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            drop(std::fs::remove_dir_all(&self.0));
        }
    }

    #[test]
    fn unpublished_directory_is_removed_on_drop() -> Result<(), Box<dyn Error>> {
        let scratch = TestDirectory::create()?;
        let target = scratch.join("result");
        let staging = StagedDirectory::create(&target)?;
        let staging_path = staging.path().to_owned();
        std::fs::write(staging.path().join("partial"), b"partial")?;

        drop(staging);

        assert!(
            !staging_path.exists(),
            "dropping unpublished staging must remove partial artifacts"
        );
        Ok(())
    }

    #[test]
    fn directory_publication_is_atomic_and_no_clobber() -> Result<(), Box<dyn Error>> {
        let scratch = TestDirectory::create()?;
        let target = scratch.join("result");
        let staging = StagedDirectory::create(&target)?;
        std::fs::write(staging.path().join("complete"), b"complete")?;
        staging.publish(&target)?;
        assert_eq!(std::fs::read(target.join("complete"))?, b"complete");

        let occupied = scratch.join("occupied");
        #[expect(
            clippy::create_dir,
            reason = "the test needs an exclusively occupied final directory"
        )]
        std::fs::create_dir(&occupied)?;
        let rejected = StagedDirectory::create(&occupied)?;
        let rejected_path = rejected.path().to_owned();
        let error = rejected
            .publish(&occupied)
            .expect_err("an existing directory must never be replaced");
        assert_eq!(error.kind(), std::io::ErrorKind::AlreadyExists);
        assert!(occupied.is_dir(), "the existing target remains a directory");
        assert!(
            !rejected_path.exists(),
            "failed publication cleans its private staging directory"
        );
        Ok(())
    }

    #[test]
    fn file_publication_is_atomic_and_no_clobber() -> Result<(), Box<dyn Error>> {
        let scratch = TestDirectory::create()?;
        let target = scratch.join("manifest.json");
        write_file_atomically(&target, b"first")?;
        assert_eq!(std::fs::read(&target)?, b"first");

        let error = write_file_atomically(&target, b"second")
            .expect_err("an existing manifest must never be replaced");
        assert_eq!(error.kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(
            std::fs::read(&target)?,
            b"first",
            "failed publication preserves the existing manifest"
        );
        Ok(())
    }
}
