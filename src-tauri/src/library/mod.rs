//! The icons the user can choose from: free ones shipped with Decklet, and packs found on this PC.
//!
//! Packs are only read where they are. Most of their licences forbid copying them into another product.

pub mod commands;
mod packs;
mod search;

use std::{
    collections::HashMap,
    io::{Cursor, Read},
    path::PathBuf,
    sync::{Arc, Mutex, OnceLock, PoisonError},
};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use zip::ZipArchive;

use crate::{model::Icon, store::ConfigFiles};
use packs::Place;
use search::Words;

/// Made by `npm run icons`. Lucide (ISC) and Simple Icons (CC0).
const FREE_ICONS: &[u8] = include_bytes!("icons.zip");
const MAX_RESULTS: usize = 200;

struct Entry {
    id: String,
    name: String,
    words: Words,
    drawing: Drawing,
}

enum Drawing {
    /// Lines, in the ink of the key.
    Line(String),
    /// A brand, with its colour.
    Logo { shape: String, color: String },
    /// A file of the user.
    File { pack: usize, place: Place },
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Pack {
    pub id: String,
    pub name: String,
    pub count: usize,
}

#[derive(Default)]
struct Catalog {
    entries: Vec<Entry>,
    by_id: HashMap<String, usize>,
    packs: Vec<Pack>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Source {
    All,
    Lines,
    Logos,
    Packs,
}

#[derive(Debug, Deserialize)]
pub struct Query {
    #[serde(default)]
    pub text: String,
    pub source: Source,
    /// Only the icons of this pack.
    #[serde(default)]
    pub pack: Option<String>,
    #[serde(default)]
    pub offset: usize,
    pub limit: usize,
}

#[derive(Debug, Serialize)]
pub struct Found {
    pub total: usize,
    pub icons: Vec<FoundIcon>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FoundIcon {
    pub id: String,
    pub name: String,
    /// True for a single-colour drawing, false for a picture.
    pub is_ink: bool,
    /// The pack, for the icons of the user.
    pub pack: Option<String>,
}

/// An icon copied in the config folder, ready for a key.
#[derive(Debug, Serialize)]
pub struct Chosen {
    pub icon: Icon,
    /// Colour of the brand.
    pub color: Option<String>,
}

/// Read on first use, then kept.
#[derive(Default)]
pub struct Library(Mutex<Option<Arc<Catalog>>>);

impl Library {
    /// Forgets the packs: a folder was added or removed, or its content changed.
    pub fn refresh(&self) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }

    pub fn packs(&self, folders: &[PathBuf]) -> Vec<Pack> {
        self.catalog(folders).packs.clone()
    }

    pub fn search(&self, folders: &[PathBuf], query: &Query) -> Found {
        self.catalog(folders).search(query)
    }

    /// Content and MIME type of an icon, by id.
    pub fn read(&self, folders: &[PathBuf], id: &str) -> Option<(Vec<u8>, &'static str)> {
        let catalog = self.catalog(folders);
        let data = catalog.get(id)?.read().inspect_err(|error| log::warn!("icon {id} not read: {error:#}")).ok()?;
        let extension = ConfigFiles::image_type(&data)?;
        Some((data, crate::model::image_mime(extension)?))
    }

    pub fn choose(&self, folders: &[PathBuf], files: &ConfigFiles, id: &str) -> Result<Chosen> {
        let catalog = self.catalog(folders);
        let entry = catalog.get(id).context("Cette icône n’existe plus.")?;
        let icon = match &entry.drawing {
            Drawing::File { .. } => files.save_image(&entry.read()?)?,
            _ => files.save_drawing(&entry.read()?)?,
        };
        let color = match &entry.drawing {
            Drawing::Logo { color, .. } => Some(color.clone()),
            _ => None,
        };
        Ok(Chosen { icon, color })
    }

    fn catalog(&self, folders: &[PathBuf]) -> Arc<Catalog> {
        let mut catalog = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        Arc::clone(catalog.get_or_insert_with(|| Arc::new(Catalog::open(folders))))
    }
}

impl Catalog {
    fn open(folders: &[PathBuf]) -> Self {
        let mut catalog = Self::default();
        if let Err(error) = catalog.add_free_icons() {
            log::error!("free icons not read: {error:#}");
        }
        for folder in folders {
            for found in packs::scan(folder) {
                let pack = catalog.packs.len();
                for (index, icon) in found.icons.into_iter().enumerate() {
                    let id = format!("pack/{}/{index}", found.id);
                    let words = Words::new(&icon.name, icon.tags.iter().map(String::as_str));
                    catalog.add(Entry { id, name: icon.name, words, drawing: Drawing::File { pack, place: icon.place } });
                }
                let count = catalog.entries.iter().filter(|entry| matches!(entry.drawing, Drawing::File { pack: other, .. } if other == pack)).count();
                catalog.packs.push(Pack { id: found.id, name: found.name, count });
            }
        }
        catalog
    }

    fn add_free_icons(&mut self) -> Result<()> {
        #[derive(Deserialize)]
        struct Free {
            name: String,
            tags: Vec<String>,
            svg: String,
            #[serde(default)]
            slug: String,
            #[serde(default)]
            hex: String,
        }
        let mut archive = ZipArchive::new(Cursor::new(FREE_ICONS))?;
        let mut read = |name: &str| -> Result<Vec<Free>> {
            let mut text = String::new();
            archive.by_name(name)?.read_to_string(&mut text)?;
            Ok(serde_json::from_str(&text)?)
        };
        for icon in read("lucide.json")? {
            let words = Words::new(&icon.name, icon.tags.iter().map(String::as_str));
            let id = format!("lines/{}", icon.name);
            self.add(Entry { id, name: icon.name.replace('-', " "), words, drawing: Drawing::Line(icon.svg) });
        }
        for icon in read("logos.json")? {
            let words = Words::new(&icon.name, icon.tags.iter().map(String::as_str).chain([icon.slug.as_str()]));
            let id = format!("logos/{}", icon.slug);
            let drawing = Drawing::Logo { shape: icon.svg, color: format!("#{}", icon.hex.to_lowercase()) };
            self.add(Entry { id, name: icon.name, words, drawing });
        }
        Ok(())
    }

    fn add(&mut self, entry: Entry) {
        self.by_id.insert(entry.id.clone(), self.entries.len());
        self.entries.push(entry);
    }

    fn get(&self, id: &str) -> Option<&Entry> {
        self.entries.get(*self.by_id.get(id)?)
    }

    fn search(&self, query: &Query) -> Found {
        let pack = query.pack.as_ref().map(|id| self.packs.iter().position(|pack| pack.id == *id));
        let candidates = self.entries.iter().filter(|entry| match (&entry.drawing, query.source) {
            (Drawing::File { pack: own, .. }, Source::Packs | Source::All) => pack.is_none_or(|wanted| wanted == Some(*own)),
            (Drawing::Line(_), Source::Lines | Source::All) | (Drawing::Logo { .. }, Source::Logos | Source::All) => pack.is_none(),
            _ => false,
        });
        let text = search::Wanted::new(&query.text);
        let found: Vec<&Entry> = if !text.is_empty() {
            let mut found: Vec<_> = candidates.filter_map(|entry| Some((text.score(&entry.words)?, entry))).collect();
            // Stable: at the same score, drawings come before logos, then packs.
            found.sort_by_key(|(score, entry)| (std::cmp::Reverse(*score), entry.name.len().min(24)));
            found.into_iter().map(|(_, entry)| entry).collect()
        } else if query.source == Source::All && pack.is_none() {
            // Nothing typed yet: what decks need most.
            USUAL.iter().filter_map(|id| self.get(id)).collect()
        } else {
            candidates.collect()
        };
        let icons = found.iter().skip(query.offset).take(query.limit.min(MAX_RESULTS)).map(|entry| entry.describe(&self.packs));
        Found { total: found.len(), icons: icons.collect() }
    }
}

impl Entry {
    fn describe(&self, packs: &[Pack]) -> FoundIcon {
        let pack = match &self.drawing {
            Drawing::File { pack, .. } => packs.get(*pack).map(|pack| pack.name.clone()),
            _ => None,
        };
        FoundIcon { id: self.id.clone(), name: self.name.clone(), is_ink: pack.is_none(), pack }
    }

    fn read(&self) -> Result<Vec<u8>> {
        let svg = |attributes: &str, shape: &str| {
            format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" {attributes}>{shape}</svg>"#).into_bytes()
        };
        Ok(match &self.drawing {
            Drawing::Line(shape) => svg(
                r##"fill="none" stroke="#000" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round""##,
                shape,
            ),
            // Solid shapes look larger than lines: a little air around them evens it out.
            Drawing::Logo { shape, .. } => svg("", &format!(r#"<g transform="translate(1.8 1.8) scale(.85)">{shape}</g>"#)),
            Drawing::File { place, .. } => place.read()?,
        })
    }
}

/// Shown before anything is typed.
const USUAL: &[&str] = &[
    "lines/mic", "lines/mic-off", "lines/headphones", "lines/volume-2", "lines/volume-x", "lines/screen-share",
    "lines/video", "lines/phone-off", "lines/play", "lines/pause", "lines/skip-back", "lines/skip-forward",
    "lines/eighth-notes", "lines/gamepad-2", "lines/crosshair", "lines/swords", "lines/bomb", "lines/trophy",
    "lines/clapperboard", "lines/camera", "lines/circle-dot", "lines/radio", "lines/monitor", "lines/tv",
    "lines/house", "lines/folder", "lines/globe", "lines/search", "lines/settings", "lines/power",
    "lines/keyboard", "lines/mouse", "lines/copy", "lines/clipboard-paste", "lines/scissors", "lines/undo-2",
    "lines/cpu", "lines/gauge", "lines/thermometer", "lines/fan", "lines/timer", "lines/clock",
    "lines/bell", "lines/bell-off", "lines/moon", "lines/sun", "lines/lightbulb", "lines/lock",
    "logos/discord", "logos/steam", "logos/obsstudio", "logos/applemusic", "logos/spotify", "logos/youtube",
    "logos/twitch", "logos/googlechrome", "logos/firefox", "logos/epicgames", "logos/riotgames", "logos/ubisoft",
];

/// The folder where the official software keeps the packs it installed.
pub fn official_packs() -> Option<PathBuf> {
    static FOLDER: OnceLock<Option<PathBuf>> = OnceLock::new();
    FOLDER.get_or_init(|| Some(PathBuf::from(std::env::var_os("APPDATA")?).join(r"Elgato\StreamDeck\IconPacks"))).clone().filter(|folder| folder.is_dir())
}

#[cfg(test)]
mod tests;
