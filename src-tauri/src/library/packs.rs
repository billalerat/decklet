//! Icon packs of the user: `.streamDeckIconPack` files, unpacked `*.sdIconPack` folders,
//! `.streamDeckAction` files, and ordinary folders of images.

use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use zip::ZipArchive;

use crate::store::MAX_IMAGE_BYTES;

const MAX_DEPTH: usize = 8;
const MAX_ICONS: usize = 60_000;
const IMAGES: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "svg"];

pub struct FoundPack {
    /// Stays the same as long as the pack does not move.
    pub id: String,
    pub name: String,
    pub icons: Vec<PackIcon>,
}

pub struct PackIcon {
    pub name: String,
    pub tags: Vec<String>,
    pub place: Place,
}

#[derive(Debug, Clone)]
pub enum Place {
    File(PathBuf),
    Zip { archive: Arc<PathBuf>, index: usize },
}

impl Place {
    pub fn read(&self) -> Result<Vec<u8>> {
        let mut data = Vec::new();
        match self {
            Self::File(path) => File::open(path)?.take(MAX_IMAGE_BYTES + 1).read_to_end(&mut data)?,
            Self::Zip { archive, index } => {
                ZipArchive::new(File::open(&**archive)?)?.by_index(*index)?.take(MAX_IMAGE_BYTES + 1).read_to_end(&mut data)?
            }
        };
        ensure!(data.len() as u64 <= MAX_IMAGE_BYTES, "Image trop lourde (5 Mo maximum).");
        Ok(data)
    }
}

/// `manifest.json` and `icons.json` of a pack.
#[derive(Default, Deserialize)]
struct Manifest {
    #[serde(rename = "Name")]
    name: String,
}

#[derive(Deserialize)]
struct Label {
    path: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    tags: Vec<String>,
}

/// Every pack in a folder and its subfolders. What cannot be read is skipped, with a line in the log.
pub fn scan(root: &Path) -> Vec<FoundPack> {
    let mut packs = Vec::new();
    let mut loose = BTreeMap::new();
    visit(root, root, 0, &mut packs, &mut loose);
    for (folder, mut icons) in loose {
        icons.truncate(MAX_ICONS);
        let name = folder.file_name().unwrap_or(folder.as_os_str()).to_string_lossy().into_owned();
        packs.push(FoundPack { id: id(&folder), name, icons });
    }
    packs.sort_by_key(|pack| pack.name.to_lowercase());
    packs
}

fn visit(root: &Path, folder: &Path, depth: usize, packs: &mut Vec<FoundPack>, loose: &mut BTreeMap<PathBuf, Vec<PackIcon>>) {
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) => return log::warn!("icon folder {} not read: {error}", folder.display()),
    };
    let mut paths: Vec<_> = entries.filter_map(|entry| entry.ok().map(|entry| entry.path())).collect();
    paths.sort();
    for path in paths {
        let extension = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
        let is_folder = path.is_dir();
        let result = match extension.as_str() {
            "sdiconpack" if is_folder => unpacked(&path).map(|pack| packs.push(pack)),
            "streamdeckiconpack" => zipped(&path).map(|pack| packs.push(pack)),
            _ if is_folder => {
                if depth < MAX_DEPTH && !path.is_symlink() {
                    visit(root, &path, depth + 1, packs, loose);
                }
                Ok(())
            }
            "streamdeckaction" => action(&path).map(|place| add_loose(root, &path, place, loose)),
            _ if IMAGES.contains(&extension.as_str()) => {
                add_loose(root, &path, Place::File(path.clone()), loose);
                Ok(())
            }
            _ => Ok(()),
        };
        if let Err(error) = result {
            log::warn!("icons of {} not read: {error:#}", path.display());
        }
    }
}

/// Images outside of any pack are grouped by the first folder below the root.
/// The folders in between describe them: "Weapons", "Eagle".
fn add_loose(root: &Path, path: &Path, place: Place, loose: &mut BTreeMap<PathBuf, Vec<PackIcon>>) {
    let folders: Vec<_> = path.strip_prefix(root).ok().and_then(Path::parent).into_iter().flat_map(Path::iter).collect();
    let group = folders.first().map_or_else(|| root.to_owned(), |first| root.join(first));
    let tags = folders.iter().skip(1).map(|folder| folder.to_string_lossy().into_owned()).collect();
    loose.entry(group).or_default().push(PackIcon { name: stem(path), tags, place });
}

fn unpacked(folder: &Path) -> Result<FoundPack> {
    let json = |name: &str| fs::read(folder.join(name)).ok();
    let images = folder.join("icons");
    let mut files: Vec<_> = fs::read_dir(&images)?.filter_map(|entry| entry.ok().map(|entry| entry.path())).filter(|path| is_image(path)).collect();
    files.sort();
    let files = files.into_iter().map(|path| {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        (name, Place::File(path))
    });
    Ok(assemble(folder, json("manifest.json"), json("icons.json"), files.collect()))
}

fn zipped(path: &Path) -> Result<FoundPack> {
    let mut archive = ZipArchive::new(File::open(path)?).context("not a zip file")?;
    let place = Arc::new(path.to_owned());
    let (mut manifest, mut labels, mut files) = (None, None, Vec::new());
    for index in 0..archive.len().min(MAX_ICONS) {
        let mut entry = archive.by_index(index)?;
        let name = entry.name()?.replace('\\', "/");
        let mut json = || -> Result<Vec<u8>> {
            let mut data = Vec::new();
            entry.by_ref().take(20 * 1024 * 1024).read_to_end(&mut data)?;
            Ok(data)
        };
        // Everything is in one folder, "<id>.sdIconPack/".
        match name.split_once('/').map_or(name.as_str(), |(_, rest)| rest) {
            "manifest.json" => manifest = Some(json()?),
            "icons.json" => labels = Some(json()?),
            rest => {
                if let Some(file) = rest.strip_prefix("icons/").filter(|file| is_image(Path::new(file))) {
                    files.push((file.to_owned(), Place::Zip { archive: Arc::clone(&place), index }));
                }
            }
        }
    }
    Ok(assemble(path, manifest, labels, files))
}

fn assemble(path: &Path, manifest: Option<Vec<u8>>, labels: Option<Vec<u8>>, files: Vec<(String, Place)>) -> FoundPack {
    let manifest: Manifest = manifest.as_deref().and_then(parse).unwrap_or_default();
    let labels: Vec<Label> = labels.as_deref().and_then(parse).unwrap_or_default();
    let labels: BTreeMap<_, _> = labels.into_iter().map(|label| (label.path.replace('\\', "/").trim_start_matches("icons/").to_owned(), label)).collect();
    let icons = files.into_iter().map(|(file, place)| {
        let label = labels.get(&file);
        let name = label.map(|label| label.name.trim()).filter(|name| !name.is_empty());
        PackIcon {
            name: tidy(name.unwrap_or(&stem(Path::new(&file)))),
            tags: label.map(|label| label.tags.clone()).unwrap_or_default(),
            place,
        }
    });
    let name = if manifest.name.is_empty() { stem(path) } else { manifest.name };
    FoundPack { id: id(path), name, icons: icons.collect() }
}

/// The picture of a key saved by the official software. Its file has the real name of the icon.
fn action(path: &Path) -> Result<Place> {
    let mut archive = ZipArchive::new(File::open(path)?).context("not a zip file")?;
    for index in 0..archive.len() {
        let entry = archive.by_index_raw(index)?;
        if is_image(Path::new(&*entry.name()?)) {
            return Ok(Place::Zip { archive: Arc::new(path.to_owned()), index });
        }
    }
    anyhow::bail!("no picture inside")
}

fn parse<T: for<'a> Deserialize<'a>>(data: &[u8]) -> Option<T> {
    // Some packs start with a byte order mark.
    let data = data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(data);
    serde_json::from_slice(data).inspect_err(|error| log::warn!("description of an icon pack not read: {error}")).ok()
}

/// "adobe fresco 018 D C09" → "adobe fresco": the codes some packs put after each name.
fn tidy(name: &str) -> String {
    let words: Vec<_> = name.split_whitespace().collect();
    let is_code = |word: &&str| {
        let mut letters = word.chars();
        letters.next().is_some_and(|first| first.is_ascii_uppercase() || first.is_ascii_digit()) && letters.all(|letter| letter.is_ascii_digit())
    };
    let codes = words.iter().rev().take_while(|word| is_code(word)).count();
    if codes >= 3 && codes < words.len() { words[..words.len() - codes].join(" ") } else { words.join(" ") }
}

fn is_image(path: &Path) -> bool {
    path.extension().is_some_and(|extension| IMAGES.contains(&extension.to_string_lossy().to_lowercase().as_str()))
}

fn stem(path: &Path) -> String {
    path.file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

fn id(path: &Path) -> String {
    let hash = Sha256::digest(path.to_string_lossy().to_lowercase().as_bytes());
    hash.iter().take(5).map(|byte| format!("{byte:02x}")).collect()
}
