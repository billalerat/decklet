//! Reads and writes the config folder:
//! `settings.json`, `profiles/<id>.json`, `images/<sha256>.<ext>`, `plugin-settings/<plugin>.json`.

use std::{
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, bail};
use serde::{Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::{
    model::{ActionSettings, Icon, ImageStyle, Profile, Settings, image_mime, is_image_file},
    pictures,
};

pub const MAX_IMAGE_BYTES: u64 = 5 * 1024 * 1024;
const WRITE_ATTEMPTS: u32 = 4;

#[derive(Debug, Clone)]
pub struct ConfigFiles {
    root: PathBuf,
}

impl ConfigFiles {
    pub fn open(root: PathBuf) -> Result<Self> {
        for folder in ["profiles", "images", "plugin-settings"] {
            let path = root.join(folder);
            fs::create_dir_all(&path).with_context(|| format!("Dossier inaccessible : {}", path.display()))?;
        }
        Ok(Self { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn read_settings(&self) -> Result<Option<Settings>> {
        read_json(&self.root.join("settings.json"))
    }

    pub fn write_settings(&self, settings: &Settings) -> Result<()> {
        write_json(&self.root.join("settings.json"), settings)
    }

    pub fn read_profiles(&self) -> Result<Vec<Profile>> {
        let mut profiles = Vec::new();
        for entry in fs::read_dir(self.root.join("profiles"))? {
            let path = entry?.path();
            if path.extension().is_some_and(|extension| extension == "json") {
                profiles.extend(read_json::<Profile>(&path)?);
            }
        }
        Ok(profiles)
    }

    pub fn write_profile(&self, profile: &Profile) -> Result<()> {
        write_json(&self.profile_path(profile.id), profile)
    }

    pub fn delete_profile(&self, id: Uuid) -> Result<()> {
        match fs::remove_file(self.profile_path(id)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error.into()),
            _ => Ok(()),
        }
    }

    /// `plugin` must come from `plugins::manifest`, which only accepts safe names.
    pub fn read_plugin_settings(&self, plugin: &str) -> Result<Option<ActionSettings>> {
        read_json(&self.plugin_settings_path(plugin))
    }

    pub fn write_plugin_settings(&self, plugin: &str, settings: &ActionSettings) -> Result<()> {
        write_json(&self.plugin_settings_path(plugin), settings)
    }

    fn plugin_settings_path(&self, plugin: &str) -> PathBuf {
        self.root.join("plugin-settings").join(format!("{plugin}.json"))
    }

    fn profile_path(&self, id: Uuid) -> PathBuf {
        self.root.join("profiles").join(format!("{id}.json"))
    }

    /// Copies an image in the config folder, so that moving the original breaks nothing.
    pub fn import_image(&self, source: &Path) -> Result<Icon> {
        if fs::metadata(source)?.len() > MAX_IMAGE_BYTES {
            bail!("Image trop lourde (5 Mo maximum).");
        }
        self.save_image(&fs::read(source)?)
    }

    pub fn save_image(&self, data: &[u8]) -> Result<Icon> {
        Ok(Icon::Image { file: self.save(data)?, style: pictures::style(data) })
    }

    /// An SVG of the library, in one colour.
    pub fn save_drawing(&self, svg: &[u8]) -> Result<Icon> {
        Ok(Icon::Image { file: self.save(svg)?, style: ImageStyle::Ink })
    }

    /// The extension that goes with some data. None when it is not an image we know.
    pub fn image_type(data: &[u8]) -> Option<&'static str> {
        detect_image_type(data)
    }

    fn save(&self, data: &[u8]) -> Result<String> {
        let Some(extension) = detect_image_type(data) else {
            bail!("Format non reconnu. Formats acceptés : PNG, JPEG, GIF, WebP, SVG.");
        };
        let hash: String = Sha256::digest(data).iter().map(|byte| format!("{byte:02x}")).collect();
        let file = format!("{hash}.{extension}");
        let target = self.root.join("images").join(&file);
        if !target.exists() {
            replace_file(&target, data)?;
        }
        Ok(file)
    }

    /// Returns None for unknown files and for any name that is not one of ours.
    pub fn read_image(&self, file: &str) -> Option<(Vec<u8>, &'static str)> {
        if !is_image_file(file) {
            return None;
        }
        let mime = image_mime(file.split_once('.')?.1)?;
        Some((fs::read(self.root.join("images").join(file)).ok()?, mime))
    }
}

/// Files with invalid content are set aside, never overwritten: the user can still repair them.
/// Files that cannot be read at all (locked, access denied) are an error instead.
fn read_json<T: DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    let data = match fs::read(path) {
        Ok(data) => data,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error).with_context(|| format!("Lecture impossible : {}", path.display())),
    };
    match serde_json::from_slice(&data) {
        Ok(value) => Ok(Some(value)),
        Err(error) => {
            let stamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
            let backup = with_suffix(path, &format!(".invalid-{stamp}"));
            log::error!("{} is invalid ({error}), moved to {}", path.display(), backup.display());
            fs::rename(path, &backup)?;
            Ok(None)
        }
    }
}

fn write_json(path: &Path, value: &impl Serialize) -> Result<()> {
    let mut data = serde_json::to_vec_pretty(value)?;
    data.push(b'\n');
    replace_file(path, &data).with_context(|| format!("Écriture impossible : {}", path.display()))
}

/// Write then rename, so that a crash never leaves a half-written file.
/// An antivirus, a sync tool or a cleaner can lock or remove the temporary file
/// in between: the whole operation is then tried again.
fn replace_file(path: &Path, data: &[u8]) -> io::Result<()> {
    let mut attempt = 1;
    loop {
        let temporary = with_suffix(path, &format!(".{}.partial", Uuid::new_v4()));
        let result = fs::write(&temporary, data).and_then(|()| fs::rename(&temporary, path));
        let Err(error) = result else { return Ok(()) };
        let _ = fs::remove_file(&temporary);
        if attempt == WRITE_ATTEMPTS {
            return Err(error);
        }
        log::warn!("write attempt {attempt} failed for {}: {error}", path.display());
        thread::sleep(Duration::from_millis(20 * u64::from(attempt)));
        attempt += 1;
    }
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = OsString::from(path);
    name.push(suffix);
    name.into()
}

fn detect_image_type(data: &[u8]) -> Option<&'static str> {
    if data.starts_with(b"\x89PNG") {
        return Some("png");
    }
    if data.starts_with(b"\xff\xd8\xff") {
        return Some("jpg");
    }
    if data.starts_with(b"GIF8") {
        return Some("gif");
    }
    if data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP") {
        return Some("webp");
    }
    let head = String::from_utf8_lossy(&data[..data.len().min(4096)]).to_lowercase();
    head.contains("<svg").then_some("svg")
}
