//! Plugin host, compatible with the public protocol of the Stream Deck SDK.
//!
//! It listens to the same events as the windows, and turns them into SDK messages. Locks are
//! always taken in the same order: the host first, then the core.

mod install;
pub mod manifest;
mod process;
mod server;

use std::{
    collections::{BTreeMap, HashMap},
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use serde_json::{Map, Value, json};
use tokio::{
    net::TcpListener,
    sync::{
        broadcast::{self, error::RecvError},
        mpsc::Sender,
    },
    task::JoinHandle,
};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::{
    actions::open_url,
    core::Core,
    model::{ActionSettings, DeckState, Display, Event, Grid, Key, Outcome, PluginInfo, PluginStatus, Position},
};
use manifest::{Action, Entry, Manifest};
use server::ServedPage;

/// The version of the official software whose features are announced to plugins.
const STREAM_DECK_VERSION: &str = "7.1.0.0";
const DEVICE: &str = "decklet-deck";
const REGISTRATION_TIMEOUT: Duration = Duration::from_secs(20);
const STOP_TIMEOUT: Duration = Duration::from_secs(3);
/// A plugin that crashes more often than this in a row is left stopped.
const RESTART_DELAYS: [u64; 4] = [1, 3, 10, 30];
const STABLE_AFTER: Duration = Duration::from_secs(60);

/// Opens the hidden pages of the plugins written in HTML. Implemented with real windows by the app.
pub trait PageOpener: Send + Sync {
    fn open(&self, label: &str, url: &str) -> Result<()>;
    fn close(&self, label: &str);
}

pub struct Folders {
    /// Plugins shipped with the app.
    pub bundled: Option<PathBuf>,
    /// Plugins of the user. They replace a bundled one with the same identifier.
    pub user: PathBuf,
    pub logs: PathBuf,
}

pub struct PluginHost {
    core: Arc<Core>,
    folders: Folders,
    pages: Box<dyn PageOpener>,
    port: u16,
    inner: Mutex<Inner>,
    /// One installation or reload at a time.
    maintenance: tokio::sync::Mutex<()>,
}

#[derive(Default)]
struct Inner {
    plugins: BTreeMap<String, Plugin>,
    /// Folders that could not be loaded, shown in the list with the reason.
    rejected: Vec<PluginInfo>,
    inspectors: HashMap<Uuid, Inspector>,
    /// Keys of plugins on the page shown.
    visible: HashMap<Uuid, VisibleKey>,
    /// Keys being held, by place: the release must reach the same key.
    held: HashMap<(Uuid, Position), Uuid>,
    overrides: HashMap<Uuid, Overrides>,
    grid: Option<Grid>,
}

struct Plugin {
    manifest: Arc<Manifest>,
    /// Registration identifier of the current run.
    session: Uuid,
    socket: Option<Sender<String>>,
    status: PluginStatus,
    message: String,
    stop: CancellationToken,
    task: Option<JoinHandle<()>>,
}

struct Inspector {
    key_id: Uuid,
    plugin: String,
    action: String,
    page: Arc<ServedPage>,
    socket: Option<Sender<String>>,
}

#[derive(Clone)]
struct VisibleKey {
    plugin: String,
    page_id: Uuid,
    position: Position,
    /// As last seen: what `willDisappear` describes no longer exists.
    key: Key,
}

/// Titles and images set by `setTitle` and `setImage`, for one state or for all.
#[derive(Default)]
struct Overrides {
    titles: HashMap<Option<usize>, String>,
    images: HashMap<Option<usize>, Arc<str>>,
}

/// Who is at the other end of a socket.
#[derive(Debug, Clone)]
pub enum Peer {
    Plugin(String),
    Inspector { session: Uuid, plugin: String, key_id: Uuid },
}

impl PluginHost {
    pub async fn start(core: Arc<Core>, folders: Folders, pages: Box<dyn PageOpener>) -> Result<Arc<Self>> {
        fs::create_dir_all(&folders.user)?;
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.context("Aucun port libre pour les plugins")?;
        let host = Arc::new(Self {
            port: listener.local_addr()?.port(),
            core,
            folders,
            pages,
            inner: Mutex::default(),
            maintenance: tokio::sync::Mutex::default(),
        });
        server::serve(&host, listener);
        // Subscribed before the plugins are loaded: no change can be missed.
        tokio::spawn(Arc::clone(&host).follow_core(host.core.subscribe()));
        host.reload().await;
        Ok(host)
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn user_folder(&self) -> &Path {
        &self.folders.user
    }

    /// Stops every plugin, reads the folders again, and starts what is there.
    pub async fn reload(self: &Arc<Self>) {
        let _guard = self.maintenance.lock().await;
        self.stop_all().await;
        self.load();
    }

    /// Installs or updates a plugin from a `.streamDeckPlugin` file. Returns its name.
    pub async fn install(self: &Arc<Self>, package: PathBuf) -> Result<String> {
        let _guard = self.maintenance.lock().await;
        let folder = self.folders.user.clone();
        let unpacked = tokio::task::spawn_blocking(move || install::unpack(&package, &folder)).await??;
        let id = unpacked.id.clone();
        self.stop_all().await;
        // The previous version may have been copied by hand under another folder name.
        let previous = plugin_folders(&self.folders.user)
            .into_iter()
            .find(|folder| manifest::folder_id(folder) == id || Manifest::load(folder).is_ok_and(|other| other.id == id));
        let folder = self.folders.user.clone();
        let result = tokio::task::spawn_blocking(move || unpacked.commit(previous.as_deref(), &folder)).await?;
        self.load();
        result?;
        Ok(self.lock().plugins.get(&id).map_or(id, |plugin| plugin.manifest.name.clone()))
    }

    pub async fn stop_all(&self) {
        let tasks: Vec<_> = {
            let mut inner = self.lock();
            inner.inspectors.clear();
            inner
                .plugins
                .values_mut()
                .filter_map(|plugin| {
                    plugin.stop.cancel();
                    plugin.socket = None;
                    plugin.task.take()
                })
                .collect()
        };
        for task in tasks {
            let _ = tokio::time::timeout(STOP_TIMEOUT, task).await;
        }
    }

    fn load(self: &Arc<Self>) {
        let mut plugins = BTreeMap::new();
        let mut rejected = Vec::new();
        for folder in self.folders.bundled.iter().chain([&self.folders.user]).flat_map(|folder| plugin_folders(folder)) {
            match Manifest::load(&folder) {
                Ok(manifest) => {
                    plugins.insert(manifest.id.clone(), Plugin::new(manifest));
                }
                Err(error) => {
                    log::error!("plugin {} rejected: {error:#}", folder.display());
                    let id = manifest::folder_id(&folder);
                    rejected.push(PluginInfo {
                        name: id.clone(),
                        id,
                        version: String::new(),
                        author: String::new(),
                        status: PluginStatus::Stopped,
                        message: format!("{error:#}"),
                    });
                }
            }
        }
        let actions = plugins.values().flat_map(|plugin| plugin.manifest.listing.clone()).collect();
        let ids: Vec<String> = plugins.keys().cloned().collect();
        {
            let mut inner = self.lock();
            inner.plugins = plugins;
            inner.rejected = rejected;
            inner.visible.clear();
            inner.overrides.clear();
            self.core.set_catalog(actions);
            self.sync(&mut inner, &self.core.state());
        }
        for id in ids {
            let task = tokio::spawn(Arc::clone(self).supervise(id.clone()));
            if let Some(plugin) = self.lock().plugins.get_mut(&id) {
                plugin.task = Some(task);
            }
        }
        self.publish_status();
    }

    /// Keeps a plugin running until it is stopped, or crashes too often.
    async fn supervise(self: Arc<Self>, id: String) {
        let Some((manifest, stop)) =
            self.lock().plugins.get(&id).map(|plugin| (Arc::clone(&plugin.manifest), plugin.stop.clone()))
        else {
            return;
        };
        let mut crashes = 0;
        loop {
            let session = Uuid::new_v4();
            if let Some(plugin) = self.lock().plugins.get_mut(&id) {
                plugin.session = session;
            }
            self.set_status(&id, PluginStatus::Starting, "");
            let started = Instant::now();
            let error = tokio::select! {
                biased; // plugins often exit by themselves when they are being stopped
                () = stop.cancelled() => return,
                error = self.run(&manifest, session) => error,
            };
            if started.elapsed() > STABLE_AFTER {
                crashes = 0;
            }
            let message = format!("{error:#}");
            log::warn!("plugin {id} ended: {message}");
            if let Some(plugin) = self.lock().plugins.get_mut(&id) {
                plugin.socket = None;
            }
            let Some(delay) = RESTART_DELAYS.get(crashes) else {
                self.set_status(&id, PluginStatus::Stopped, &message);
                return;
            };
            crashes += 1;
            self.set_status(&id, PluginStatus::Failing, &message);
            tokio::select! {
                () = tokio::time::sleep(Duration::from_secs(*delay)) => {}
                () = stop.cancelled() => return,
            }
        }
    }

    /// Runs the plugin once. Returns why it ended.
    async fn run(&self, manifest: &Manifest, session: Uuid) -> anyhow::Error {
        let page = match &manifest.entry {
            Entry::Page(entry) => {
                let label = format!("plugin-{session}");
                if let Err(error) = self.pages.open(&label, &self.page_url(session, entry)) {
                    return error.context("La page du plugin ne s’ouvre pas");
                }
                Some(OpenPage { pages: &*self.pages, label })
            }
            _ => None,
        };
        let mut child = None;
        if page.is_none() {
            let registration = process::Registration {
                port: self.port,
                uuid: session.to_string(),
                info: self.registration_info(manifest),
            };
            match process::spawn(manifest, &registration, &self.log_path(&manifest.id)).await {
                Ok(process) => child = Some(process),
                Err(error) => return error,
            }
        }
        let ended = async {
            match &mut child {
                Some(child) => child.wait().await,
                None => std::future::pending().await,
            }
        };
        tokio::pin!(ended);
        let status = tokio::select! {
            status = &mut ended => status,
            () = tokio::time::sleep(REGISTRATION_TIMEOUT) => {
                let is_silent = self.lock().plugins.get(&manifest.id).is_some_and(|plugin| plugin.socket.is_none());
                if is_silent {
                    self.set_status(&manifest.id, PluginStatus::Failing, "Le plugin est lancé, mais ne se connecte pas.");
                }
                ended.await
            }
        };
        match status {
            Ok(status) => anyhow::anyhow!("Le plugin s’est arrêté ({status}). Détails dans son journal."),
            Err(error) => error.into(),
        }
    }

    fn log_path(&self, id: &str) -> PathBuf {
        self.folders.logs.join(format!("{id}.log"))
    }

    fn page_url(&self, session: Uuid, entry: &str) -> String {
        let entry = percent_encoding::utf8_percent_encode(entry.trim_start_matches('/'), PATH_CHARACTERS);
        format!("http://127.0.0.1:{}/files/{session}/{entry}", self.port)
    }

    // ----- Events of the core -----

    async fn follow_core(self: Arc<Self>, mut events: broadcast::Receiver<Event>) {
        loop {
            match events.recv().await {
                Ok(Event::State { state }) => self.sync(&mut self.lock(), &state),
                Ok(Event::KeyDown { page_id, position }) => self.key_down(page_id, position),
                Ok(Event::KeyUp { page_id, position }) => self.key_up(page_id, position),
                Ok(_) => {}
                Err(RecvError::Lagged(count)) => {
                    log::warn!("plugin host missed {count} events");
                    self.sync(&mut self.lock(), &self.core.state());
                }
                Err(RecvError::Closed) => return,
            }
        }
    }

    /// Tells plugins what changed between the last state and this one.
    fn sync(&self, inner: &mut Inner, state: &DeckState) {
        let profile = &state.profile;
        if inner.grid.is_some_and(|grid| grid != profile.grid) {
            let message = json!({ "event": "deviceDidChange", "device": DEVICE, "deviceInfo": device_info(profile.grid) });
            inner.plugins.values().for_each(|plugin| plugin.send(&message));
        }
        inner.grid = Some(profile.grid);

        let mut visible = HashMap::new();
        if let Some(page) = profile.page(state.active_page_id) {
            for (position, key) in page.keys.iter().filter(|(position, _)| profile.grid.contains(**position)) {
                if let Some(plugin) = inner.owner(&key.action_id) {
                    let key = VisibleKey { plugin, page_id: page.id, position: *position, key: key.clone() };
                    visible.insert(key.key.id, key);
                }
            }
        }
        let previous = std::mem::replace(&mut inner.visible, visible);
        for (id, old) in &previous {
            if !inner.visible.get(id).is_some_and(|new| new.is_same_place(old)) {
                inner.send_key_event("willDisappear", old);
            }
        }
        for (id, new) in &inner.visible {
            match previous.get(id) {
                Some(old) if new.is_same_place(old) => {
                    if old.key.title != new.key.title {
                        inner.send_title_event(new);
                    }
                }
                _ => inner.send_key_event("willAppear", new),
            }
        }

        // Every page of the profile, so that the next one shown is ready at once.
        let keys: HashMap<Uuid, &Key> =
            profile.pages.iter().flat_map(|page| page.keys.values()).map(|key| (key.id, key)).collect();
        inner.overrides.retain(|id, _| keys.contains_key(id));
        self.core.retain_displays(|id| keys.contains_key(&id));
        self.core.show(keys.values().filter_map(|key| inner.display(key)).collect());
    }

    fn key_down(&self, page_id: Uuid, position: Position) {
        let mut inner = self.lock();
        let Some(id) = inner
            .visible
            .iter()
            .find(|(_, visible)| visible.page_id == page_id && visible.position == position)
            .map(|(id, _)| *id)
        else {
            return;
        };
        inner.held.insert((page_id, position), id);
        let Some(pressed) = self.current(&inner, id) else { return };
        match inner.plugins.get(&pressed.plugin) {
            Some(plugin) if plugin.socket.is_none() => {
                let message = format!("Le plugin « {} » ne répond pas.", plugin.manifest.name);
                self.core.show_outcome(id, Outcome::Alert, message);
            }
            _ => inner.send_key_event("keyDown", &pressed),
        }
    }

    fn key_up(&self, page_id: Uuid, position: Position) {
        let mut inner = self.lock();
        let Some(id) = inner.held.remove(&(page_id, position)) else { return };
        let released = self.current(&inner, id).or_else(|| {
            // The page changed while the key was held: it still gets its release.
            let key = self.core.key(id)?;
            Some(VisibleKey { plugin: inner.owner(&key.action_id)?, page_id, position, key })
        });
        let Some(released) = released else { return };
        let is_connected = inner.plugins.get(&released.plugin).is_some_and(|plugin| plugin.socket.is_some());
        inner.send_key_event("keyUp", &released);
        if is_connected && inner.action(&released.key).is_some_and(|action| action.toggles) {
            let states = inner.action(&released.key).map_or(1, |action| action.states.len());
            self.core.edit_key(id, |key| key.state = (key.state + 1) % states);
        }
    }

    /// A visible key with its latest settings, which the last state event may not hold yet.
    fn current(&self, inner: &Inner, id: Uuid) -> Option<VisibleKey> {
        let visible = inner.visible.get(&id)?;
        Some(VisibleKey { key: self.core.key(id)?, ..visible.clone() })
    }

    // ----- Connections -----

    /// Accepts a client that knows a registration identifier.
    pub fn connect(&self, event: &str, session: Uuid, socket: Sender<String>) -> Option<Peer> {
        let mut inner = self.lock();
        if event == "registerPropertyInspector" {
            let inspector = inner.inspectors.get_mut(&session)?;
            inspector.socket = Some(socket);
            let (plugin, key_id) = (inspector.plugin.clone(), inspector.key_id);
            inner.send_inspector_event("propertyInspectorDidAppear", session);
            return Some(Peer::Inspector { session, plugin, key_id });
        }
        if event != "registerPlugin" {
            return None;
        }
        let grid = self.core.state().profile.grid;
        let (id, plugin) = inner.plugins.iter_mut().find(|(_, plugin)| plugin.session == session)?;
        let id = id.clone();
        plugin.socket = Some(socket);
        plugin.status = PluginStatus::Running;
        plugin.message.clear();
        plugin.send(&json!({ "event": "deviceDidConnect", "device": DEVICE, "deviceInfo": device_info(grid) }));
        for visible in inner.visible.values().filter(|visible| visible.plugin == id) {
            inner.send_key_event("willAppear", visible);
        }
        drop(inner);
        self.publish_status();
        Some(Peer::Plugin(id))
    }

    pub fn disconnect(&self, peer: &Peer, session: Uuid) {
        let mut inner = self.lock();
        match peer {
            Peer::Inspector { session, .. } => {
                inner.send_inspector_event("propertyInspectorDidDisappear", *session);
                inner.inspectors.remove(session);
            }
            Peer::Plugin(id) => {
                let Some(plugin) = inner.plugins.get_mut(id).filter(|plugin| plugin.session == session) else { return };
                plugin.socket = None;
                if plugin.status == PluginStatus::Running {
                    plugin.status = PluginStatus::Failing;
                    plugin.message = "Le plugin s’est déconnecté.".into();
                }
                drop(inner);
                self.publish_status();
            }
        }
    }

    /// Handles a message from a plugin or a property inspector.
    pub fn receive(&self, peer: &Peer, message: Value) {
        let text = |name: &str| message.get(name).and_then(Value::as_str);
        let Some(event) = text("event") else { return };
        let payload = message.get("payload").unwrap_or(&Value::Null);
        let request_id = text("id");
        let plugin = match peer {
            Peer::Plugin(id) | Peer::Inspector { plugin: id, .. } => id.as_str(),
        };

        // Messages about the plugin as a whole.
        match event {
            "logMessage" => {
                let line = payload.get("message").map(plain_text).unwrap_or_default();
                if let Err(error) = process::write_log(&self.log_path(plugin), &line) {
                    log::warn!("log of {plugin} not written: {error}");
                }
                return;
            }
            "openUrl" => {
                let url = payload.get("url").and_then(Value::as_str).unwrap_or_default().to_owned();
                let plugin = plugin.to_owned();
                tokio::spawn(async move {
                    if let Err(error) = open_url::open(&url).await {
                        log::warn!("{plugin} could not open an address: {error}");
                    }
                });
                return;
            }
            "setGlobalSettings" => {
                let Some(settings) = payload.as_object() else { return };
                self.core.set_plugin_settings(plugin, settings.clone());
                let message = global_settings_event(settings, None);
                let inner = self.lock();
                match peer {
                    Peer::Inspector { .. } => inner.send_to_plugin(plugin, &message),
                    Peer::Plugin(_) => inner.send_to_inspectors(&message, |inspector| inspector.plugin == plugin),
                }
                return;
            }
            "getGlobalSettings" => {
                let settings = self.core.plugin_settings(plugin);
                self.lock().reply(peer, &global_settings_event(&settings, request_id));
                return;
            }
            _ => {}
        }

        // Messages about one key, which must belong to the plugin.
        let context = match peer {
            Peer::Inspector { key_id, .. } => Some(*key_id),
            Peer::Plugin(_) => text("context").and_then(|context| context.parse().ok()),
        };
        let Some(key) = context.and_then(|id| self.core.key(id)) else { return };
        let mut inner = self.lock();
        if inner.owner(&key.action_id).as_deref() != Some(plugin) {
            log::warn!("{plugin} tried to change the key of another plugin");
            return;
        }
        match event {
            "setSettings" => {
                let Some(settings) = payload.as_object() else { return };
                let key = Key { settings: settings.clone(), ..key };
                let message = inner.key_event("didReceiveSettings", &inner.place(key.clone()), None);
                match peer {
                    Peer::Inspector { .. } => inner.send_to_plugin(plugin, &message),
                    Peer::Plugin(_) => inner.send_to_inspectors(&message, |inspector| inspector.key_id == key.id),
                }
                self.core.edit_key(key.id, |stored| stored.settings = key.settings);
            }
            "getSettings" => {
                let message = inner.key_event("didReceiveSettings", &inner.place(key), request_id);
                inner.reply(peer, &message);
            }
            "setResources" => {
                let Some(resources) = payload.as_object() else { return };
                self.core.edit_key(key.id, |stored| stored.resources = resources.clone());
            }
            "getResources" => {
                let message = inner.key_event("didReceiveResources", &inner.place(key), request_id);
                inner.reply(peer, &message);
            }
            "sendToPlugin" => {
                let message =
                    json!({ "event": event, "action": key.action_id, "context": key.id, "payload": payload });
                inner.send_to_plugin(plugin, &message);
            }
            "sendToPropertyInspector" => {
                let message =
                    json!({ "event": event, "action": key.action_id, "context": key.id, "payload": payload });
                inner.send_to_inspectors(&message, |inspector| inspector.key_id == key.id);
            }
            "showOk" => self.core.show_outcome(key.id, Outcome::Ok, String::new()),
            "showAlert" => self.core.show_outcome(key.id, Outcome::Alert, String::new()),
            "setState" => {
                let states = inner.action(&key).map_or(1, |action| action.states.len());
                let state = payload.get("state").and_then(Value::as_u64).and_then(|state| usize::try_from(state).ok());
                if let Some(state) = state.filter(|state| *state < states && *state != key.state) {
                    self.core.edit_key(key.id, |stored| stored.state = state);
                }
            }
            "setTitle" => {
                let title = payload.get("title").filter(|title| !title.is_null()).map(plain_text);
                inner.overrides.entry(key.id).or_default().set_title(state_of(payload), title);
                self.core.show(inner.display(&key).into_iter().collect());
            }
            "setImage" => {
                let image = payload.get("image").and_then(Value::as_str).filter(|image| !image.is_empty());
                let image = match (image, inner.plugins.get(plugin)) {
                    (Some(image), Some(owner)) => {
                        let loaded = manifest::runtime_image(&owner.manifest.root, image);
                        if loaded.is_none() {
                            let start: String = image.chars().take(80).collect();
                            log::warn!("{plugin} sent an unusable image: {start}");
                            return;
                        }
                        loaded
                    }
                    _ => None,
                };
                inner.overrides.entry(key.id).or_default().set_image(state_of(payload), image);
                self.core.show(inner.display(&key).into_iter().collect());
            }
            // Dials, touch strips and profiles shipped with plugins.
            _ => log::info!("{plugin} used {event}, which is not supported"),
        }
    }

    // ----- Property inspector -----

    /// Prepares the settings page of a key. Returns its address, or None if it has none.
    pub fn open_inspector(&self, key_id: Uuid) -> Option<String> {
        let key = self.core.key(key_id)?;
        let mut inner = self.lock();
        let plugin = inner.owner(&key.action_id)?;
        let entry = inner.action(&key)?.inspector.clone()?.replace('\\', "/");
        let manifest = Arc::clone(&inner.plugins.get(&plugin)?.manifest);
        let session = Uuid::new_v4();
        let mut action_info = inner.key_event("", &inner.place(key.clone()), None);
        if let Some(info) = action_info.as_object_mut() {
            info.remove("event");
        }
        let arguments = vec![
            self.port.to_string(),
            session.to_string(),
            "registerPropertyInspector".into(),
            self.registration_info(&manifest),
            action_info.to_string(),
        ];
        // Pages that were asked for and never connected.
        inner.inspectors.retain(|_, inspector| inspector.socket.is_some());
        let page = Arc::new(ServedPage { root: manifest.root.clone(), entry: entry.clone(), arguments });
        inner.inspectors.insert(session, Inspector { key_id, plugin, action: key.action_id, page, socket: None });
        Some(self.page_url(session, &entry))
    }

    fn page(&self, session: Uuid) -> Option<Arc<ServedPage>> {
        let inner = self.lock();
        if let Some(inspector) = inner.inspectors.get(&session) {
            return Some(Arc::clone(&inspector.page));
        }
        let plugin = inner.plugins.values().find(|plugin| plugin.session == session)?;
        let Entry::Page(entry) = &plugin.manifest.entry else { return None };
        let info = self.registration_info(&plugin.manifest);
        Some(Arc::new(ServedPage {
            root: plugin.manifest.root.clone(),
            entry: entry.clone(),
            arguments: vec![self.port.to_string(), session.to_string(), "registerPlugin".into(), info],
        }))
    }

    // ----- Helpers -----

    fn registration_info(&self, manifest: &Manifest) -> String {
        let mut device = device_info(self.core.state().profile.grid);
        device["id"] = DEVICE.into();
        json!({
            "application": {
                "font": "Segoe UI",
                "language": "fr",
                "platform": if cfg!(target_os = "macos") { "mac" } else { "windows" },
                "platformVersion": if cfg!(target_os = "macos") { "14.0" } else { "10" },
                "version": STREAM_DECK_VERSION,
            },
            "colors": {
                "buttonMouseOverBackgroundColor": "#464646FF",
                "buttonPressedBackgroundColor": "#303030FF",
                "buttonPressedBorderColor": "#646464FF",
                "buttonPressedTextColor": "#969696FF",
                "highlightColor": "#FF9D4DFF",
            },
            "devicePixelRatio": 2,
            "devices": [device],
            "plugin": { "uuid": manifest.id, "version": manifest.version },
        })
        .to_string()
    }

    fn set_status(&self, id: &str, status: PluginStatus, message: &str) {
        if let Some(plugin) = self.lock().plugins.get_mut(id) {
            plugin.status = status;
            plugin.message = message.into();
        }
        self.publish_status();
    }

    fn publish_status(&self) {
        let inner = self.lock();
        let running = inner.plugins.values().map(|plugin| PluginInfo {
            id: plugin.manifest.id.clone(),
            name: plugin.manifest.name.clone(),
            version: plugin.manifest.version.clone(),
            author: plugin.manifest.author.clone(),
            status: plugin.status,
            message: plugin.message.clone(),
        });
        // Under the lock, so that windows receive the changes in order.
        self.core.set_plugins(running.chain(inner.rejected.iter().cloned()).collect());
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Plugin {
    fn new(manifest: Manifest) -> Self {
        Self {
            manifest: Arc::new(manifest),
            session: Uuid::new_v4(),
            socket: None,
            status: PluginStatus::Starting,
            message: String::new(),
            stop: CancellationToken::new(),
            task: None,
        }
    }

    fn send(&self, message: &Value) {
        send(self.socket.as_ref(), message);
    }
}

impl VisibleKey {
    fn is_same_place(&self, other: &Self) -> bool {
        self.position == other.position && self.page_id == other.page_id && self.key.action_id == other.key.action_id
    }
}

impl Inner {
    fn owner(&self, action_id: &str) -> Option<String> {
        self.plugins.iter().find(|(_, plugin)| plugin.manifest.actions.contains_key(action_id)).map(|(id, _)| id.clone())
    }

    fn action(&self, key: &Key) -> Option<&Action> {
        self.plugins.values().find_map(|plugin| plugin.manifest.actions.get(&key.action_id))
    }

    /// Where a key is, or was if it is no longer shown.
    fn place(&self, key: Key) -> VisibleKey {
        match self.visible.get(&key.id) {
            Some(visible) => VisibleKey { key, ..visible.clone() },
            None => VisibleKey {
                plugin: String::new(),
                page_id: Uuid::nil(),
                position: Position { column: 0, row: 0 },
                key,
            },
        }
    }

    fn key_event(&self, event: &str, visible: &VisibleKey, request_id: Option<&str>) -> Value {
        let key = &visible.key;
        let mut payload = json!({
            "settings": key.settings,
            "coordinates": { "column": visible.position.column, "row": visible.position.row },
            "controller": "Keypad",
            "isInMultiAction": false,
            "resources": key.resources,
        });
        if self.action(key).is_some_and(|action| action.states.len() > 1) {
            payload["state"] = key.state.into();
        }
        let mut message = json!({
            "action": key.action_id,
            "event": event,
            "context": key.id,
            "device": DEVICE,
            "payload": payload,
        });
        if let Some(id) = request_id {
            message["id"] = id.into();
        }
        message
    }

    fn send_key_event(&self, event: &str, visible: &VisibleKey) {
        self.send_to_plugin(&visible.plugin, &self.key_event(event, visible, None));
    }

    fn send_title_event(&self, visible: &VisibleKey) {
        let mut message = self.key_event("titleParametersDidChange", visible, None);
        let state = self.action(&visible.key).map(|action| action.state(visible.key.state)).cloned().unwrap_or_default();
        message["payload"]["title"] = visible.key.title.as_str().into();
        message["payload"]["titleParameters"] = json!({
            "fontFamily": "",
            "fontSize": 12,
            "fontStyle": "",
            "fontUnderline": false,
            "showTitle": state.show_title,
            "titleAlignment": state.alignment,
            "titleColor": state.color,
        });
        self.send_to_plugin(&visible.plugin, &message);
    }

    fn send_inspector_event(&self, event: &str, session: Uuid) {
        if let Some(inspector) = self.inspectors.get(&session) {
            let message = json!({
                "event": event, "action": inspector.action, "context": inspector.key_id, "device": DEVICE,
            });
            self.send_to_plugin(&inspector.plugin, &message);
        }
    }

    fn send_to_plugin(&self, id: &str, message: &Value) {
        if let Some(plugin) = self.plugins.get(id) {
            plugin.send(message);
        }
    }

    fn send_to_inspectors(&self, message: &Value, filter: impl Fn(&Inspector) -> bool) {
        for inspector in self.inspectors.values().filter(|inspector| filter(inspector)) {
            send(inspector.socket.as_ref(), message);
        }
    }

    fn reply(&self, peer: &Peer, message: &Value) {
        match peer {
            Peer::Plugin(id) => self.send_to_plugin(id, message),
            Peer::Inspector { session, .. } => {
                send(self.inspectors.get(session).and_then(|inspector| inspector.socket.as_ref()), message);
            }
        }
    }

    /// What a key shows: set by the plugin at run time, or else by its manifest.
    fn display(&self, key: &Key) -> Option<Display> {
        let state = self.action(key)?.state(key.state);
        let overrides = self.overrides.get(&key.id);
        let title = overrides.and_then(|set| set.titles.get(&Some(key.state)).or_else(|| set.titles.get(&None)));
        let image = overrides.and_then(|set| set.images.get(&Some(key.state)).or_else(|| set.images.get(&None)));
        Some(Display {
            key_id: key.id,
            title: title.unwrap_or(&state.title).clone(),
            image: image.or(state.image.as_ref()).cloned(),
            show_title: state.show_title,
            title_alignment: state.alignment.clone(),
            title_color: state.color.clone(),
            ..Display::default()
        })
    }
}

impl Action {
    fn state(&self, index: usize) -> &manifest::ActionState {
        self.states.get(index).unwrap_or(&self.states[0])
    }
}

impl Overrides {
    fn set_title(&mut self, state: Option<usize>, title: Option<String>) {
        set(&mut self.titles, state, title);
    }

    fn set_image(&mut self, state: Option<usize>, image: Option<Arc<str>>) {
        set(&mut self.images, state, image);
    }
}

/// Without a state, a value applies to all of them and replaces what each one had.
fn set<T>(values: &mut HashMap<Option<usize>, T>, state: Option<usize>, value: Option<T>) {
    if state.is_none() {
        values.clear();
    }
    match value {
        Some(value) => values.insert(state, value),
        None => values.remove(&state),
    };
}

/// Closes the page of a plugin when its run ends, whatever the reason.
struct OpenPage<'a> {
    pages: &'a dyn PageOpener,
    label: String,
}

impl Drop for OpenPage<'_> {
    fn drop(&mut self) {
        self.pages.close(&self.label);
    }
}

const PATH_CHARACTERS: &percent_encoding::AsciiSet =
    &percent_encoding::NON_ALPHANUMERIC.remove(b'/').remove(b'.').remove(b'-').remove(b'_');

fn send(socket: Option<&Sender<String>>, message: &Value) {
    let Some(socket) = socket else { return };
    if socket.try_send(message.to_string()).is_err() {
        log::warn!("a plugin is too slow, message dropped");
    }
}

fn plugin_folders(folder: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(folder).into_iter().flatten();
    let mut folders: Vec<_> =
        entries.filter_map(|entry| Some(entry.ok()?.path())).filter(|path| install::is_plugin(path)).collect();
    folders.sort();
    folders
}

fn device_info(grid: Grid) -> Value {
    // Type 0 is the classic Stream Deck, the one every plugin knows.
    json!({ "name": "Decklet", "type": 0, "size": { "columns": grid.columns, "rows": grid.rows } })
}

fn global_settings_event(settings: &ActionSettings, request_id: Option<&str>) -> Value {
    let mut message = Map::new();
    message.insert("event".into(), "didReceiveGlobalSettings".into());
    message.insert("payload".into(), json!({ "settings": settings }));
    if let Some(id) = request_id {
        message.insert("id".into(), id.into());
    }
    Value::Object(message)
}

fn state_of(payload: &Value) -> Option<usize> {
    payload.get("state")?.as_u64()?.try_into().ok()
}

/// JavaScript plugins sometimes send a number where a text is expected.
fn plain_text(value: &Value) -> String {
    value.as_str().map_or_else(|| value.to_string(), str::to_owned)
}

#[cfg(test)]
mod tests;
