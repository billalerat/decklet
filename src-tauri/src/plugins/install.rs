//! Installs `*.streamDeckPlugin` packages: zip files that hold one `*.sdPlugin` folder.

use std::{
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
    thread,
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use uuid::Uuid;
use zip::ZipArchive;

use super::manifest::{EXTENSION, Manifest};

const MAX_FILES: usize = 50_000;
const MAX_BYTES: u64 = 2 * 1024 * 1024 * 1024;

/// A package unpacked next to its final place. Removed on drop unless it was moved.
pub struct Unpacked {
    folder: PathBuf,
    plugin: PathBuf,
    pub id: String,
}

impl Drop for Unpacked {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

pub fn unpack(package: &Path, plugins: &Path) -> Result<Unpacked> {
    let mut archive = ZipArchive::new(File::open(package)?).context("Ce fichier n’est pas un plugin Stream Deck.")?;
    ensure!(archive.len() <= MAX_FILES, "Ce plugin contient trop de fichiers.");
    let folder = plugins.join(format!(".install-{}", Uuid::new_v4()));
    let mut unpacked = Unpacked { plugin: PathBuf::new(), id: String::new(), folder };
    fs::create_dir_all(&unpacked.folder)?;

    let mut remaining = MAX_BYTES;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index)?;
        // None for paths that would escape the folder.
        let path = entry.enclosed_name().context("Ce plugin contient un chemin dangereux.")?;
        ensure!(!entry.is_symlink(), "Ce plugin contient un lien, ce qui n’est pas accepté.");
        let target = unpacked.folder.join(path);
        if entry.is_dir() {
            fs::create_dir_all(&target)?;
            continue;
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        // Counted while writing: the sizes announced by the archive can lie.
        let written = io::copy(&mut entry.by_ref().take(remaining + 1), &mut File::create(&target)?)?;
        ensure!(written <= remaining, "Ce plugin est trop volumineux.");
        remaining -= written;
    }

    let mut plugins = fs::read_dir(&unpacked.folder)?.filter_map(|entry| Some(entry.ok()?.path())).filter(|path| is_plugin(path));
    unpacked.plugin = match (plugins.next(), plugins.next()) {
        (Some(plugin), None) => plugin,
        _ => bail!("Ce fichier ne contient pas un plugin Stream Deck."),
    };
    unpacked.id = Manifest::load(&unpacked.plugin)?.id;
    Ok(unpacked)
}

impl Unpacked {
    /// Puts the plugin in place. The previous version, already stopped, is only removed at the end.
    pub fn commit(self, previous: Option<&Path>, plugins: &Path) -> Result<()> {
        let target = plugins.join(format!("{}.{EXTENSION}", self.id));
        let backup = self.folder.join("previous");
        if let Some(previous) = previous {
            rename_when_free(previous, &backup).context("L’ancienne version est encore utilisée. Réessaie dans un instant.")?;
        }
        if let Err(error) = fs::rename(&self.plugin, &target) {
            if let Some(previous) = previous {
                fs::rename(&backup, previous)?;
            }
            return Err(error).context("Installation impossible");
        }
        Ok(())
    }
}

/// The programs of a plugin that was just stopped can hold its folder for a moment.
fn rename_when_free(from: &Path, to: &Path) -> io::Result<()> {
    for _ in 0..20 {
        if fs::rename(from, to).is_ok() {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(100));
    }
    fs::rename(from, to)
}

pub fn is_plugin(path: &Path) -> bool {
    path.is_dir() && path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case(EXTENSION))
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use zip::{ZipWriter, write::SimpleFileOptions};

    use super::*;

    const MANIFEST: &str = r#"{"UUID":"com.test.zip","CodePath":"app.js","Actions":[{"UUID":"com.test.zip.a"}]}"#;

    fn package(folder: &Path, files: &[(&str, &str)]) -> PathBuf {
        let path = folder.join("test.streamDeckPlugin");
        let mut zip = ZipWriter::new(File::create(&path).unwrap());
        for (name, content) in files {
            zip.start_file(*name, SimpleFileOptions::default()).unwrap();
            zip.write_all(content.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
        path
    }

    #[test]
    fn installs_then_updates() {
        let folder = tempfile::tempdir().unwrap();
        let plugins = folder.path().join("plugins");
        let target = plugins.join("com.test.zip.sdPlugin");
        for (version, previous) in [("one", None), ("two", Some(target.as_path()))] {
            let files = [("x.sdPlugin/manifest.json", MANIFEST), ("x.sdPlugin/app.js", version)];
            unpack(&package(folder.path(), &files), &plugins).unwrap().commit(previous, &plugins).unwrap();
            assert_eq!(fs::read_to_string(target.join("app.js")).unwrap(), version);
            assert_eq!(fs::read_dir(&plugins).unwrap().count(), 1, "nothing left behind");
        }
    }

    #[test]
    fn refuses_other_files() {
        let folder = tempfile::tempdir().unwrap();
        let plugins = folder.path().join("plugins");
        let evil = [("x.sdPlugin/manifest.json", MANIFEST), ("../../evil.txt", "x")];
        assert!(unpack(&package(folder.path(), &evil), &plugins).is_err());
        assert!(unpack(&package(folder.path(), &[("readme.txt", "x")]), &plugins).is_err());
        assert!(!folder.path().join("evil.txt").exists() && fs::read_dir(&plugins).unwrap().count() == 0);
    }
}
