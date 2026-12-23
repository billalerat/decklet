//! Reads the profiles of the official software: `.streamDeckProfile` and `.streamDeckAction` files,
//! and the profiles it keeps on this PC. Nothing is ever written there.

use std::{
    collections::{BTreeSet, HashMap},
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;
use zip::ZipArchive;

use crate::{
    actions::{self, builtin},
    model::{ActionSettings, Grid, Icon, Key, MAX_COLUMNS, MAX_ROWS, Page, Position, Profile, Size, clean_name},
    store::{Clip, ConfigFiles},
};

const MAX_FILES: usize = 20_000;
const MAX_BYTES: u64 = 512 * 1024 * 1024;
const MAX_PAGES: usize = 500;

/// Files of a package, by path in lower case with `/`.
type Files = HashMap<String, Vec<u8>>;

#[derive(Debug)]
pub struct Imported<T> {
    pub content: T,
    pub count: usize,
    /// Actions that Decklet does not have, by name.
    pub missing: BTreeSet<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Top {
    #[serde(default)]
    name: String,
    pages: Pages,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Pages {
    #[serde(default)]
    pages: Vec<Uuid>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct Sheet {
    name: String,
    controllers: Vec<Controller>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Controller {
    #[serde(default)]
    actions: Option<HashMap<String, Action>>,
    #[serde(default, rename = "Type")]
    kind: String,
}

#[derive(Clone, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct Action {
    #[serde(rename = "UUID")]
    uuid: String,
    name: String,
    settings: Option<ActionSettings>,
    state: usize,
    states: Vec<State>,
    /// The lists of a multi-action.
    actions: Option<Vec<ActionList>>,
    auto_exit: Option<AutoExit>,
    multi_action_delays: Option<Delays>,
}

#[derive(Clone, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct ActionList {
    actions: Option<Vec<Action>>,
}

#[derive(Clone, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct State {
    title: Option<String>,
    image: Option<String>,
    show_title: Option<bool>,
}

#[derive(Clone, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct AutoExit {
    delay: f64,
    enabled: bool,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Delays {
    delay1: u64,
    delay2: u64,
}

/// A profile of the official software found on this PC: its folder and its name.
pub fn installed() -> Vec<(PathBuf, String)> {
    let Some(root) = std::env::var_os("APPDATA").map(|root| PathBuf::from(root).join(r"Elgato\StreamDeck\ProfilesV3")) else { return Vec::new() };
    let folders = fs::read_dir(root).into_iter().flatten().filter_map(|entry| Some(entry.ok()?.path()));
    folders
        .filter_map(|folder| {
            let top: Top = parse(&fs::read(folder.join("manifest.json")).ok()?)?;
            Some((folder, top.name))
        })
        .collect()
}

pub fn read_profile(path: &Path, files: &ConfigFiles) -> Result<Imported<Profile>> {
    let mut reader = Reader::open(path, files)?;
    let top: Top = parse(&reader.source[&format!("{}manifest.json", reader.root)]).context("Profil illisible.")?;
    let ids: Vec<Uuid> = top.pages.pages.iter().copied().filter(|id| reader.sheets.contains_key(id)).collect();
    ensure!(!ids.is_empty(), "Ce profil ne contient aucune page.");
    let mut pages = Vec::new();
    for (index, id) in ids.into_iter().enumerate() {
        reader.read_page(id, None, format!("Page {}", index + 1), &mut pages)?;
    }
    let fallback = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let name: String = [top.name, fallback].into_iter().find(|name| !name.trim().is_empty()).unwrap_or_default().chars().take(60).collect();
    let content = Profile {
        version: 1,
        id: Uuid::new_v4(),
        name: clean_name(&name).unwrap_or_else(|_| "Profil importé".into()),
        grid: grid_for(&pages),
        apps: Vec::new(),
        pages,
    };
    Ok(Imported { content, count: reader.count, missing: reader.missing })
}

/// A file with a single key.
pub fn read_key(path: &Path, files: &ConfigFiles) -> Result<Imported<Clip>> {
    let mut reader = Reader::open(path, files)?;
    let id = reader.sheets.iter().find(|(_, (_, sheet))| keypad(sheet).next().is_some()).map(|(id, _)| *id);
    let mut pages = Vec::new();
    reader.read_page(id.context("Ce fichier ne contient aucune touche.")?, None, String::new(), &mut pages)?;
    let mut first = pages.remove(0);
    let (_, key) = first.keys.pop_first().context("Ce fichier ne contient aucune touche.")?;
    // The folder of the key hung from the page that is left out.
    Ok(Imported { content: Clip { key, pages }, count: reader.count, missing: reader.missing })
}

struct Reader<'a> {
    source: Files,
    /// Path of the profile inside the package, with a `/` at the end, or empty.
    root: String,
    /// Each page, with its folder.
    sheets: HashMap<Uuid, (String, Sheet)>,
    files: &'a ConfigFiles,
    count: usize,
    missing: BTreeSet<String>,
}

impl<'a> Reader<'a> {
    fn open(path: &Path, files: &'a ConfigFiles) -> Result<Self> {
        let source = if path.is_dir() { read_folder(path)? } else { read_zip(path)? };
        // "Profiles/<id>.sdProfile/manifest.json", or "manifest.json" for a folder of this PC.
        let is_top = |name: &&String| name.ends_with("manifest.json") && parse::<Top>(&source[*name]).is_some();
        let top = source.keys().filter(is_top).min_by_key(|name| name.len()).context("Ce fichier n’est pas un profil Stream Deck récent.")?;
        let root = top.trim_end_matches("manifest.json").to_owned();
        let sheets = source
            .iter()
            .filter_map(|(name, data)| {
                let folder = name.strip_prefix(&root)?.strip_prefix("profiles/")?.strip_suffix("/manifest.json")?;
                Some((page_id(folder)?, (format!("{root}profiles/{folder}/"), parse(data)?)))
            })
            .collect();
        Ok(Self { root, sheets, source, files, count: 0, missing: BTreeSet::new() })
    }

    /// Adds a page, then the pages of its folders. Each one is read once: a loop cannot hang.
    fn read_page(&mut self, id: Uuid, parent: Option<Uuid>, name: String, pages: &mut Vec<Page>) -> Result<()> {
        let Some((folder, sheet)) = self.sheets.remove(&id) else { bail!("Une page de ce profil manque.") };
        ensure!(pages.len() < MAX_PAGES, "Ce profil contient trop de pages.");
        let name = if sheet.name.trim().is_empty() { name } else { sheet.name.clone() };
        let mut page = Page::new(clean_name(&name).unwrap_or_else(|_| "Page".into()), parent);
        let index = pages.len();
        pages.push(page.clone());
        for (place, action) in keypad(&sheet) {
            let Ok(position) = place.parse::<Position>() else { continue };
            if position.column >= MAX_COLUMNS || position.row >= MAX_ROWS || action.uuid.is_empty() {
                continue;
            }
            if action.uuid.ends_with("profile.backtoparent") {
                page.auto_back = action.auto_exit.as_ref().filter(|exit| exit.enabled && parent.is_some()).map(|exit| exit.delay.clamp(0.0, 60.0) as u8);
            }
            let mut key = self.read_key(action, &folder);
            if key.action_id == builtin::FOLDER {
                let child = action.settings.as_ref().and_then(|settings| settings.get("ProfileUUID")?.as_str()?.parse().ok());
                let first = pages.len();
                let title = if key.title.is_empty() { "Dossier".to_owned() } else { key.title.replace('\n', " ") };
                if child.is_none_or(|child| self.read_page(child, Some(page.id), title, pages).is_err()) {
                    continue;
                }
                key.settings.insert("pageId".into(), pages[first].id.to_string().into());
            }
            self.count += 1;
            page.keys.insert(position, key);
        }
        pages[index] = page;
        Ok(())
    }

    fn read_key(&mut self, action: &Action, folder: &str) -> Key {
        let (action_id, settings) = self.convert(action);
        let state = action.states.get(action.state).or(action.states.first()).cloned().unwrap_or_default();
        let image = state.image.and_then(|image| {
            let data = self.source.get(&format!("{folder}{}", image.replace('\\', "/")).to_lowercase())?;
            self.files.save_image(data).ok()
        });
        let title = state.title.filter(|_| state.show_title.unwrap_or(true)).unwrap_or_default();
        // Blank lines only made room for the icon in the middle.
        let title: Vec<_> = title.lines().map(str::trim).filter(|line| !line.is_empty()).collect();
        Key {
            id: Uuid::new_v4(),
            title: title.join("\n").chars().take(120).collect(),
            icon: image.unwrap_or(Icon::Default),
            background: builtin::find(&action_id).map_or(builtin::GRAPHITE, |action| action.background).into(),
            size: Size::default(),
            action_id,
            settings,
            state: 0,
            double: None,
            long: None,
            pinned: false,
            resources: ActionSettings::new(),
        }
    }

    /// The action of Decklet that does the same, with its settings.
    /// An unknown one is kept as it is: it will work once its plugin is installed.
    fn convert(&mut self, action: &Action) -> (String, ActionSettings) {
        let old = Value::Object(action.settings.clone().unwrap_or_default());
        let text = |name: &str| old[name].as_str().unwrap_or_default().to_owned();
        let number = |name: &str| old[name].as_i64().unwrap_or(0);
        let uuid = action.uuid.strip_prefix("com.elgato.streamdeck.").unwrap_or(&action.uuid);
        let step = |action_id: &str, settings: Value| Some((action_id.to_owned(), settings));

        let converted = match uuid {
            "system.hotkey" => step(builtin::KEYS, shortcut(&old["Hotkeys"][0], action.multi_action_delays.as_ref())),
            "system.hotkeyswitch" => {
                let steps: Vec<_> = (0..2).map(|index| json!({ "actionId": builtin::KEYS, "settings": shortcut(&old["Hotkeys"][index], None) })).collect();
                step(builtin::MULTI, json!({ "mode": "alternate", "steps": steps }))
            }
            "system.website" => step(builtin::OPEN_URL, json!({ "url": text("path") })),
            "system.open" | "system.openapp" => {
                let path = [text("path"), text("app_path"), text("bundle_path")].into_iter().find(|path| !path.is_empty()).unwrap_or_default();
                step(builtin::RUN, json!({ "mode": "app", "path": path.trim_matches('"'), "args": text("args") }))
            }
            "system.text" => {
                step(builtin::KEYS, json!({ "mode": "text", "text": text("pastedText"), "enter": old["isSendingEnter"].as_bool().unwrap_or(false) }))
            }
            "system.multimedia" => match number("actionIdx") {
                0 => step(builtin::MEDIA, json!({ "command": "previous" })),
                1 | 3 => step(builtin::MEDIA, json!({ "command": "toggle" })),
                2 => step(builtin::MEDIA, json!({ "command": "next" })),
                4 => step(builtin::VOLUME, json!({ "target": "master", "change": "mute" })),
                5 => step(builtin::VOLUME, json!({ "target": "master", "change": "up", "amount": 5 })),
                6 => step(builtin::VOLUME, json!({ "target": "master", "change": "down", "amount": 5 })),
                _ => None,
            },
            "system.timer" => step(builtin::TIMER, json!({ "kind": "timer", "seconds": number("duration").max(1), "sound": text("sound") != "none" })),
            "page.next" => step(builtin::PAGE, json!({ "target": "next" })),
            "page.previous" => step(builtin::PAGE, json!({ "target": "previous" })),
            "profile.openchild" => step(builtin::FOLDER, json!({})),
            "profile.backtoparent" => step(builtin::BACK, json!({})),
            "multiactions.routine" => step(builtin::MULTI, json!({ "mode": "sequence", "steps": self.steps(action, 0) })),
            "multiactions.random" => step(builtin::MULTI, json!({ "mode": "random", "steps": self.steps(action, 0) })),
            "com.elgato.discord.streamtoggle" => step(builtin::DISCORD_SCREEN, json!({})),
            "com.elgato.discord.mute" => step(builtin::DISCORD_MUTE, json!({})),
            "com.elgato.discord.deafen" => step(builtin::DISCORD_DEAFEN, json!({})),
            "com.elgato.discord.uservolumecontrolbutton" => step(builtin::DISCORD_PERSON, json!({})),
            "com.nativehardwaremonitor.cpu" => step(builtin::MONITOR, json!({ "sensor": "cpu" })),
            "com.nativehardwaremonitor.ram" => step(builtin::MONITOR, json!({ "sensor": "memory" })),
            "com.nativehardwaremonitor.nvidiagpu" => step(builtin::MONITOR, json!({ "sensor": "gpu" })),
            "com.nativehardwaremonitor.nvidiagputemp" => step(builtin::MONITOR, json!({ "sensor": "gpuTemperature" })),
            _ => None,
        };
        if let Some((action_id, Value::Object(changes))) = converted {
            let mut settings = actions::default_settings(&action_id);
            settings.extend(changes);
            return (action_id, settings);
        }
        self.missing.insert(if action.name.is_empty() { action.uuid.clone() } else { action.name.clone() });
        (action.uuid.clone(), action.settings.clone().unwrap_or_default())
    }

    /// The steps of a multi-action. "Delay" is not a step here but the wait of the one before it.
    fn steps(&mut self, action: &Action, list: usize) -> Vec<Value> {
        let mut steps: Vec<Value> = Vec::new();
        let inside = action.actions.as_ref().and_then(|lists| lists.get(list)?.actions.clone()).unwrap_or_default();
        for step in inside {
            if step.uuid.ends_with("multiactions.delay") {
                let settings = step.settings.unwrap_or_default();
                let delay = ["delay", "Delay", "duration"].iter().find_map(|name| settings.get(*name)?.as_f64()).unwrap_or(0.0);
                if let Some(last) = steps.last_mut() {
                    last["wait"] = json!(last["wait"].as_u64().unwrap_or(0) + delay.max(0.0) as u64);
                }
                continue;
            }
            let wait = step.multi_action_delays.as_ref().map_or(100, |delays| delays.delay2);
            let (action_id, settings) = self.convert(&step);
            if builtin::can_be_a_step(&action_id) {
                steps.push(json!({ "actionId": action_id, "settings": settings, "wait": wait }));
            }
        }
        steps
    }
}

/// Keys only: dials and touch strips have no equivalent.
fn keypad(sheet: &Sheet) -> impl Iterator<Item = (&String, &Action)> {
    let mut keys: Vec<_> = sheet
        .controllers
        .iter()
        .filter(|controller| controller.kind.is_empty() || controller.kind == "Keypad")
        .flat_map(|controller| controller.actions.iter().flatten())
        .collect();
    // Always in the same order, so that pages are too.
    keys.sort_by_key(|(place, _)| place.as_str().to_owned());
    keys.into_iter()
}

/// The usual grids when the keys fit in one, so that the free cells are there too.
fn grid_for(pages: &[Page]) -> Grid {
    let positions = || pages.iter().flat_map(|page| page.keys.keys());
    let columns = positions().map(|position| position.column + 1).max().unwrap_or(1);
    let rows = positions().map(|position| position.row + 1).max().unwrap_or(1);
    let usual = [Grid { columns: 5, rows: 3 }, Grid { columns: 8, rows: 4 }];
    usual.into_iter().find(|grid| columns <= grid.columns && rows <= grid.rows).unwrap_or(Grid { columns, rows })
}

/// `{ "mode": "shortcut", ... }` from a key of the official software, which uses Windows key codes.
fn shortcut(key: &Value, delays: Option<&Delays>) -> Value {
    let is_on = |name: &str| key[name].as_bool().unwrap_or(false);
    // -1 stands for "no key".
    let code = key["VKeyCode"].as_i64().and_then(|code| u32::try_from(code).ok());
    let shortcut = code.and_then(key_name).map(|(code, key)| {
        json!({ "ctrl": is_on("KeyCtrl"), "shift": is_on("KeyShift"), "alt": is_on("KeyOption"), "meta": is_on("KeyCmd"), "code": code, "key": key })
    });
    json!({ "mode": "shortcut", "shortcut": shortcut, "hold": delays.map_or(0, |delays| delays.delay1) })
}

/// `KeyboardEvent.code` and `KeyboardEvent.key` for a Windows key code.
fn key_name(code: u32) -> Option<(String, String)> {
    let named = |name: &str| Some((name.to_owned(), name.to_owned()));
    match code {
        0x08 => named("Backspace"),
        0x09 => named("Tab"),
        0x0d => named("Enter"),
        0x1b => named("Escape"),
        0x20 => Some(("Space".into(), " ".into())),
        0x21 => named("PageUp"),
        0x22 => named("PageDown"),
        0x23 => named("End"),
        0x24 => named("Home"),
        0x25 => named("ArrowLeft"),
        0x26 => named("ArrowUp"),
        0x27 => named("ArrowRight"),
        0x28 => named("ArrowDown"),
        0x2c => named("PrintScreen"),
        0x2d => named("Insert"),
        0x2e => named("Delete"),
        0x30..=0x39 | 0x41..=0x5a => {
            let letter = char::from_u32(code)?.to_ascii_lowercase();
            let name = if letter.is_ascii_digit() { format!("Digit{letter}") } else { format!("Key{}", letter.to_ascii_uppercase()) };
            Some((name, letter.to_string()))
        }
        0x60..=0x69 => named(&format!("Numpad{}", code - 0x60)),
        0x70..=0x83 => named(&format!("F{}", code - 0x6f)),
        0xad => named("AudioVolumeMute"),
        0xae => named("AudioVolumeDown"),
        0xaf => named("AudioVolumeUp"),
        0xb0 => named("MediaTrackNext"),
        0xb1 => named("MediaTrackPrevious"),
        0xb3 => named("MediaPlayPause"),
        // Punctuation depends on the layout: these are the American ones, as saved.
        0xba => Some(("Semicolon".into(), ";".into())),
        0xbb => Some(("Equal".into(), "=".into())),
        0xbc => Some(("Comma".into(), ",".into())),
        0xbd => Some(("Minus".into(), "-".into())),
        0xbe => Some(("Period".into(), ".".into())),
        0xbf => Some(("Slash".into(), "/".into())),
        _ => None,
    }
}

/// Folders of pages are named after the id of the page, as such or in base 32 without the letter U.
fn page_id(folder: &str) -> Option<Uuid> {
    if let Ok(id) = folder.parse() {
        return Some(id);
    }
    const LETTERS: &str = "0123456789abcdefghijklmnopqrstvw";
    let code = folder.get(..26).filter(|_| folder.len() == 27)?;
    let mut value: u128 = 0;
    for (index, letter) in code.chars().enumerate() {
        let digit = LETTERS.find(letter)? as u128;
        // 26 letters hold 130 bits: the last two only fill the gap.
        value = if index < 25 { value << 5 | digit } else { value << 3 | digit >> 2 };
    }
    Some(Uuid::from_u128(value))
}

fn parse<T: for<'a> Deserialize<'a>>(data: &[u8]) -> Option<T> {
    serde_json::from_slice(data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(data)).ok()
}

fn read_zip(path: &Path) -> Result<Files> {
    let mut archive = ZipArchive::new(File::open(path)?).context("Ce fichier n’est pas un profil Stream Deck.")?;
    ensure!(archive.len() <= MAX_FILES, "Ce profil contient trop de fichiers.");
    let mut files = Files::new();
    let mut remaining = MAX_BYTES;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index)?;
        if entry.is_file() {
            let name = entry.name()?.replace('\\', "/").to_lowercase();
            let mut data = Vec::new();
            // Counted while reading: the sizes announced by the archive can lie.
            entry.by_ref().take(remaining + 1).read_to_end(&mut data)?;
            remaining = remaining.checked_sub(data.len() as u64).context("Ce profil est trop volumineux.")?;
            files.insert(name, data);
        }
    }
    Ok(files)
}

fn read_folder(root: &Path) -> Result<Files> {
    let mut files = Files::new();
    let mut folders = vec![root.to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(&folder)? {
            let path = entry?.path();
            if path.is_dir() {
                folders.push(path);
            } else {
                ensure!(files.len() < MAX_FILES, "Ce profil contient trop de fichiers.");
                let name = path.strip_prefix(root)?.to_string_lossy().replace('\\', "/").to_lowercase();
                files.insert(name, fs::read(&path)?);
            }
        }
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_the_names_of_old_folders() {
        // A folder of a profile shipped with the official software, and an id made of ones.
        assert_eq!(page_id("9c43c0a0-1617-44f3-8552-6f67b5c20506"), "9c43c0a0-1617-44f3-8552-6f67b5c20506".parse().ok());
        assert_eq!(page_id(&format!("{}sz", "w".repeat(25))), Some(Uuid::from_u128(u128::MAX)));
        assert_eq!(page_id("images"), None);
    }

    #[test]
    fn imports_pages_folders_and_multi_actions() {
        let folder = tempfile::tempdir().unwrap();
        let files = ConfigFiles::open(folder.path().join("config")).unwrap();
        let profile = folder.path().join("mine.sdProfile");
        let [first, child, other] = [Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(3)];
        let write = |path: &str, value: Value| {
            let path = profile.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, value.to_string()).unwrap();
        };
        let page = |id: Uuid, actions: Value| write(&format!("Profiles/{id}/manifest.json"), json!({ "Controllers": [{ "Actions": actions, "Type": "Keypad" }], "Name": "" }));
        let hotkey = |code: i32, ctrl: bool| json!({ "UUID": "com.elgato.streamdeck.system.hotkey", "MultiActionDelays": { "Delay1": 40, "Delay2": 70 }, "Settings": { "Hotkeys": [{ "KeyCtrl": ctrl, "VKeyCode": code }] } });
        write("manifest.json", json!({ "Name": "Le mien", "Pages": { "Pages": [first, other], "Default": other }, "Version": "3.0" }));
        page(first, json!({
            "0,0": { "UUID": "com.elgato.streamdeck.profile.openchild", "Settings": { "ProfileUUID": child }, "States": [{ "Title": "Mes\n\n\njeux" }] },
            "1,0": { "UUID": "com.elgato.streamdeck.multiactions.routine", "Settings": {}, "Actions": [{ "Actions": [hotkey(36, false), hotkey(38, false)] }] },
            "2,0": { "UUID": "com.unknown.thing", "Name": "Inconnue", "Settings": { "a": 1 } },
            "3,0": { "UUID": "com.elgato.streamdeck.profile.openchild", "Settings": { "ProfileUUID": child } },
        }));
        page(child, json!({
            "0,0": { "UUID": "com.elgato.streamdeck.profile.backtoparent", "AutoExit": { "Enabled": true, "Delay": 2 } },
            "4,2": hotkey(67, true),
        }));
        page(other, Value::Null);

        let imported = read_profile(&profile, &files).unwrap();
        let profile = imported.content;
        assert_eq!((profile.name.as_str(), profile.grid, imported.count), ("Le mien", Grid { columns: 5, rows: 3 }, 5));
        assert_eq!(imported.missing.iter().collect::<Vec<_>>(), ["Inconnue"]);
        let key = |page: &Page, place: &str| page.keys[&place.parse::<Position>().unwrap()].clone();
        let home = &profile.pages[0];
        let inside = profile.pages.iter().find(|page| page.parent_id == Some(home.id)).unwrap();
        assert_eq!((key(home, "0,0").title.as_str(), inside.name.as_str(), inside.auto_back), ("Mes\njeux", "Mes jeux", Some(2)));
        assert_eq!(crate::store::folder_page(&key(home, "0,0")), Some(inside.id));
        assert!(!home.keys.contains_key(&"3,0".parse().unwrap()), "a folder can only be opened from one place");
        assert_eq!(key(home, "2,0").settings["a"], 1);
        let steps = &key(home, "1,0").settings["steps"];
        assert_eq!((steps[1]["settings"]["shortcut"]["code"].as_str(), steps[1]["settings"]["hold"].as_u64(), steps[1]["wait"].as_u64()), (Some("ArrowUp"), Some(40), Some(70)));
        assert_eq!(key(inside, "4,2").settings["shortcut"]["key"], "c");
        assert!(key(inside, "4,2").settings["shortcut"]["ctrl"].as_bool().unwrap());
    }

    /// Real files, to check by hand: DECKLET_REAL_FILES="folder;folder" cargo test real_files -- --nocapture
    #[test]
    fn reads_real_files() {
        let Ok(folders) = std::env::var("DECKLET_REAL_FILES") else { return };
        let config = tempfile::tempdir().unwrap();
        let files = ConfigFiles::open(config.path().into()).unwrap();
        let mut waiting: Vec<PathBuf> = folders.split(';').map(PathBuf::from).collect();
        let (mut keys, mut steps) = (0, 0);
        while let Some(path) = waiting.pop() {
            let extension = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
            if path.is_dir() {
                waiting.extend(fs::read_dir(&path).unwrap().map(|entry| entry.unwrap().path()));
            } else if extension == "streamdeckprofile" {
                let Imported { content, count, missing } = read_profile(&path, &files).unwrap();
                println!("{}: {count} keys, {} pages, {:?}, missing {missing:?}", path.display(), content.pages.len(), content.grid);
            } else if extension == "streamdeckaction" {
                let imported = read_key(&path, &files).unwrap_or_else(|error| panic!("{}: {error:#}", path.display()));
                assert_ne!(imported.content.key.icon, Icon::Default, "{}", path.display());
                keys += 1;
                steps += imported.content.key.settings.get("steps").and_then(|steps| steps.as_array()).map_or(0, Vec::len);
            }
        }
        println!("{keys} single keys, {steps} steps");
    }
}
