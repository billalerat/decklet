//! Reads `*.sdPlugin/manifest.json`. Lenient on purpose: many published plugins predate the
//! official schema, so only what is needed to run them is required.

use std::{
    collections::HashMap,
    fs,
    path::{Component, Path, PathBuf},
    sync::Arc,
};

use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, prelude::BASE64_STANDARD};
use serde::Deserialize;
use serde_json::Value;

use crate::model::PluginAction;

pub const EXTENSION: &str = "sdPlugin";
const PLATFORM: &str = if cfg!(target_os = "macos") { "mac" } else { "windows" };
const LANGUAGE: &str = "fr";
const MAX_IMAGE_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawManifest {
    #[serde(default)]
    name: String,
    #[serde(default)]
    author: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    category: String,
    code_path: Option<String>,
    code_path_win: Option<String>,
    code_path_mac: Option<String>,
    property_inspector_path: Option<String>,
    #[serde(default)]
    actions: Vec<RawAction>,
    /// Absent from older manifests, where the name of the folder is the identifier.
    #[serde(rename = "UUID")]
    uuid: Option<String>,
    #[serde(rename = "OS", default)]
    os: Vec<RawPlatform>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawPlatform {
    platform: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawAction {
    #[serde(rename = "UUID")]
    uuid: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    tooltip: String,
    icon: Option<String>,
    property_inspector_path: Option<String>,
    controllers: Option<Vec<String>>,
    #[serde(rename = "OS")]
    os: Option<Vec<String>>,
    #[serde(default)]
    states: Vec<RawState>,
    #[serde(default)]
    disable_automatic_states: bool,
    #[serde(default = "yes")]
    visible_in_actions_list: bool,
    #[serde(default = "yes")]
    user_title_enabled: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawState {
    image: Option<String>,
    #[serde(default)]
    title: String,
    #[serde(default = "yes")]
    show_title: bool,
    title_alignment: Option<String>,
    title_color: Option<String>,
}

fn yes() -> bool {
    true
}

/// How to start a plugin.
#[derive(Debug, Clone, PartialEq)]
pub enum Entry {
    Node(PathBuf),
    Program(PathBuf),
    /// Older plugins are a web page, relative to the folder of the plugin.
    Page(String),
}

#[derive(Debug)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub author: String,
    pub version: String,
    /// Canonical path of the `*.sdPlugin` folder.
    pub root: PathBuf,
    pub entry: Entry,
    pub actions: HashMap<String, Action>,
    /// In the order of the manifest.
    pub listing: Vec<PluginAction>,
}

#[derive(Debug)]
pub struct Action {
    pub inspector: Option<String>,
    pub toggles: bool,
    /// Never empty.
    pub states: Vec<ActionState>,
}

#[derive(Debug, Clone)]
pub struct ActionState {
    pub image: Option<Arc<str>>,
    pub title: String,
    pub show_title: bool,
    pub alignment: String,
    pub color: String,
}

impl Manifest {
    pub fn load(folder: &Path) -> Result<Self> {
        let root = folder.canonicalize().context("Dossier inaccessible")?;
        let text = fs::read(root.join("manifest.json")).context("manifest.json est absent")?;
        let text = text.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&text);
        if serde_json::from_slice::<Value>(text).is_err() {
            bail!("manifest.json est illisible. Les plugins protégés du Marketplace Elgato ne marchent que dans son logiciel.");
        }
        let raw: RawManifest = serde_json::from_slice(text).context("manifest.json est incomplet")?;

        let id = raw.uuid.filter(|id| !id.is_empty()).unwrap_or_else(|| folder_id(folder));
        ensure!(is_safe_id(&id), "Identifiant de plugin invalide : {id}");
        ensure!(
            raw.os.is_empty() || raw.os.iter().any(|os| os.platform.eq_ignore_ascii_case(PLATFORM)),
            "Ce plugin n’est pas prévu pour ce système."
        );
        let specific = if PLATFORM == "mac" { raw.code_path_mac } else { raw.code_path_win };
        let code = specific.or(raw.code_path).filter(|path| !path.is_empty()).context("CodePath est absent")?;
        let entry = find_entry(&root, &code)?;

        let translations = Translations::load(&root);
        let name = translations.get("Name").unwrap_or(raw.name);
        let category = translations.get("Category").unwrap_or(raw.category);
        let mut actions = HashMap::new();
        let mut listing = Vec::new();
        for action in raw.actions {
            if action.os.is_some_and(|os| !os.iter().any(|name| name.eq_ignore_ascii_case(PLATFORM))) {
                continue;
            }
            // Dials and touch strips have no equivalent on a grid of keys.
            let is_key = action.controllers.is_none_or(|list| list.iter().any(|name| name == "Keypad"));
            if !is_key {
                continue;
            }
            let inspector = action
                .property_inspector_path
                .or_else(|| raw.property_inspector_path.clone())
                .filter(|path| resolve(&root, path).is_some());
            listing.push(PluginAction {
                name: translations.of(&action.uuid, "Name").unwrap_or(action.name),
                tooltip: translations.of(&action.uuid, "Tooltip").unwrap_or(action.tooltip),
                category: if category.is_empty() { name.clone() } else { category.clone() },
                icon: action.icon.and_then(|path| load_image(&root, &path)),
                is_listed: action.visible_in_actions_list,
                user_title_enabled: action.user_title_enabled,
                has_inspector: inspector.is_some(),
                id: action.uuid.clone(),
            });
            let mut states: Vec<ActionState> = action.states.into_iter().map(|state| state.load(&root)).collect();
            if states.is_empty() {
                states.push(ActionState::default());
            }
            let toggles = states.len() > 1 && !action.disable_automatic_states;
            actions.insert(action.uuid, Action { inspector, toggles, states });
        }
        ensure!(!actions.is_empty(), "Ce plugin n’a aucune action utilisable sur une touche.");
        Ok(Self { id, name, author: raw.author, version: raw.version, root, entry, actions, listing })
    }
}

impl RawState {
    fn load(self, root: &Path) -> ActionState {
        let default = ActionState::default();
        ActionState {
            image: self.image.and_then(|path| load_image(root, &path)),
            title: self.title,
            show_title: self.show_title,
            alignment: self
                .title_alignment
                .filter(|value| matches!(value.as_str(), "top" | "middle" | "bottom"))
                .unwrap_or(default.alignment),
            color: self.title_color.filter(|color| color.starts_with('#')).unwrap_or(default.color),
        }
    }
}

impl Default for ActionState {
    fn default() -> Self {
        Self {
            image: None,
            title: String::new(),
            show_title: true,
            alignment: "bottom".into(),
            color: "#ffffff".into(),
        }
    }
}

/// `fr.json`, next to the manifest.
struct Translations(Value);

impl Translations {
    fn load(root: &Path) -> Self {
        let text = fs::read(root.join(format!("{LANGUAGE}.json"))).unwrap_or_default();
        Self(serde_json::from_slice(text.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&text)).unwrap_or_default())
    }

    fn get(&self, name: &str) -> Option<String> {
        self.0.get(name)?.as_str().filter(|text| !text.is_empty()).map(str::to_owned)
    }

    fn of(&self, action: &str, name: &str) -> Option<String> {
        self.0.get(action)?.get(name)?.as_str().filter(|text| !text.is_empty()).map(str::to_owned)
    }
}

pub fn folder_id(folder: &Path) -> String {
    folder.file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

/// Identifiers become file names.
fn is_safe_id(id: &str) -> bool {
    id.len() <= 150
        && id.starts_with(|c: char| c.is_ascii_alphanumeric())
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

fn find_entry(root: &Path, code: &str) -> Result<Entry> {
    let missing = || format!("Fichier du plugin introuvable : {code}");
    // Windows manifests may leave ".exe" out.
    let path = resolve(root, code).or_else(|| resolve(root, &format!("{code}.exe"))).with_context(missing)?;
    let extension = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    Ok(match extension.as_str() {
        "js" | "mjs" | "cjs" => Entry::Node(path),
        "html" | "htm" => Entry::Page(code.replace('\\', "/")),
        _ => Entry::Program(path),
    })
}

/// A file of the plugin. None if it does not exist, or lies outside the folder.
pub fn resolve(root: &Path, path: &str) -> Option<PathBuf> {
    let path = path.replace('\\', "/");
    let path = Path::new(path.trim_start_matches('/'));
    if path.components().any(|part| matches!(part, Component::Prefix(_))) {
        return None;
    }
    let path = root.join(path).canonicalize().ok()?;
    (path.starts_with(root) && path.is_file()).then_some(path)
}

/// Manifests leave the extension out, and may ship a double-size version.
fn load_image(root: &Path, path: &str) -> Option<Arc<str>> {
    ["", ".svg", "@2x.png", ".png", ".gif", ".jpg", ".webp"]
        .iter()
        .find_map(|suffix| resolve(root, &format!("{path}{suffix}")))
        .and_then(|file| read_image(&file))
}

fn read_image(file: &Path) -> Option<Arc<str>> {
    let mime = mime_guess::from_path(file).first().filter(|mime| mime.type_() == "image")?;
    if fs::metadata(file).ok()?.len() > MAX_IMAGE_BYTES {
        return None;
    }
    Some(format!("data:{};base64,{}", mime.essence_str(), BASE64_STANDARD.encode(fs::read(file).ok()?)).into())
}

/// The image of a `setImage`: a data URL, an SVG document, or a file of the plugin.
pub fn runtime_image(root: &Path, image: &str) -> Option<Arc<str>> {
    let image = image.trim();
    if image.starts_with("<svg") || image.starts_with("<?xml") {
        return Some(format!("data:image/svg+xml;base64,{}", BASE64_STANDARD.encode(image)).into());
    }
    if let Some(rest) = image.strip_prefix("data:") {
        let (kind, data) = rest.split_once(',')?;
        if !kind.starts_with("image/") {
            return None;
        }
        // Plugins often leave SVG colours unescaped, which cuts the URL at the first "#".
        return Some(if kind.contains("base64") { image.into() } else { format!("data:{kind},{}", data.replace('#', "%23")).into() });
    }
    load_image(root, image)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plugin(manifest: &str) -> (tempfile::TempDir, PathBuf) {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().join("com.test.old.sdPlugin");
        fs::create_dir_all(root.join("images")).unwrap();
        fs::write(root.join("manifest.json"), manifest).unwrap();
        fs::write(root.join("app.js"), "").unwrap();
        fs::write(root.join("images/key@2x.png"), "png").unwrap();
        fs::write(folder.path().join("secret.png"), "secret").unwrap();
        (folder, root)
    }

    #[test]
    fn reads_an_old_manifest() {
        let (_folder, root) = plugin(
            "\u{feff}{\"Name\":\"Old\",\"CodePath\":\"nope.exe\",\"CodePathWin\":\"app.js\",\"CodePathMac\":\"app.js\",
              \"Actions\":[{\"UUID\":\"com.test.old.a\",\"Name\":\"A\",\"States\":[{\"Image\":\"images/key\",\"FontSize\":\"12\"},{}]},
                           {\"UUID\":\"com.test.old.dial\",\"Controllers\":[\"Encoder\"]}]}",
        );
        fs::write(root.join("fr.json"), r#"{"com.test.old.a":{"Name":"Bonjour"}}"#).unwrap();
        let manifest = Manifest::load(&root).unwrap();
        assert_eq!(manifest.id, "com.test.old");
        assert!(matches!(manifest.entry, Entry::Node(_)));
        assert_eq!(manifest.listing.len(), 1);
        assert_eq!((manifest.listing[0].name.as_str(), manifest.listing[0].category.as_str()), ("Bonjour", "Old"));
        let action = &manifest.actions["com.test.old.a"];
        assert!(action.toggles && action.states[0].image.as_ref().unwrap().starts_with("data:image/png;base64,"));
    }

    #[test]
    fn explains_what_is_wrong() {
        let error = |manifest: &str| format!("{:#}", Manifest::load(&plugin(manifest).1).unwrap_err());
        assert!(error("\u{1}DRM").contains("protégés"));
        assert!(error(r#"{"CodePath":"gone.exe","Actions":[]}"#).contains("introuvable"));
        assert!(error(r#"{"CodePath":"app.js","Actions":[]}"#).contains("aucune action"));
        assert!(error(r#"{"CodePath":"app.js","OS":[{"Platform":"beos"}]}"#).contains("système"));
        assert!(error(r#"{"CodePath":"app.js","UUID":"../evil"}"#).contains("invalide"));
    }

    #[test]
    fn keeps_files_inside_the_plugin() {
        let (_folder, root) = plugin("{}");
        let root = root.canonicalize().unwrap();
        assert!(resolve(&root, "images\\key@2x.png").is_some());
        assert!(resolve(&root, "../secret.png").is_none());
        assert!(resolve(&root, "C:/Windows/win.ini").is_none());
        assert!(runtime_image(&root, "../secret.png").is_none());
        assert!(runtime_image(&root, "data:text/html,x").is_none());
        assert_eq!(&*runtime_image(&root, "data:image/svg+xml,<svg fill='#fff'/>").unwrap(), "data:image/svg+xml,<svg fill='%23fff'/>");
    }
}
