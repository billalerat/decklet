//! Controls the Discord app of this PC: microphone, sound, voice channels.
//!
//! One connection stays open: Discord undoes the voice settings changed by an application as
//! soon as it disconnects.

mod icons;
mod ipc;
mod oauth;
#[cfg(windows)]
pub mod picker;
mod vault;

use std::{
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use anyhow::{Context, Result};
use serde::Serialize;
use serde_json::{Value, json};
use tokio::sync::{broadcast::error::RecvError, mpsc, watch};

pub use icons::display;

use crate::{
    actions::builtin,
    core::Core,
    model::{Event, Key},
};
use ipc::{Client, Notification, RpcError};
use oauth::TokenServer;
use vault::{Account, Vault};

const RETRY: Duration = Duration::from_secs(5);

/// Real addresses, replaced in tests.
#[derive(Debug, Clone)]
pub struct Endpoints {
    pub pipe: String,
    pub api: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self { pipe: "discord-ipc-".into(), api: "https://discord.com/api".into() }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Link {
    /// No application identifier yet.
    #[default]
    NotConfigured,
    /// Discord is not running.
    Offline,
    Connecting,
    /// The user must allow Decklet once.
    LoggedOut,
    /// Discord is asking the user.
    Authorizing,
    Connected,
}

/// Everything the interface and the keys need to know.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscordState {
    pub link: Link,
    pub client_id: String,
    pub user: String,
    /// Why the last attempt failed.
    pub error: String,
    pub voice: Option<Voice>,
    /// Voice channel the user is in.
    pub channel_id: Option<String>,
    /// The others in this channel.
    pub people: Vec<Person>,
    /// Whether the user allowed it, then whether it is on.
    pub can_share_screen: bool,
    pub is_sharing_screen: bool,
    pub can_use_camera: bool,
    pub is_camera_on: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Person {
    pub id: String,
    pub name: String,
    /// From 0 to 200 %.
    pub volume: f64,
    pub mute: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sound {
    pub id: String,
    pub name: String,
    pub guild_id: String,
}

/// Who is logged in, and what they allowed.
struct Login {
    id: String,
    name: String,
    scopes: Vec<String>,
}

/// About the people of one channel.
const PEOPLE_EVENTS: [&str; 3] = ["VOICE_STATE_CREATE", "VOICE_STATE_UPDATE", "VOICE_STATE_DELETE"];

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Voice {
    pub mute: bool,
    pub deaf: bool,
    pub push_to_talk: bool,
    pub input: Audio,
    pub output: Audio,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Audio {
    pub volume: f64,
    pub device_id: String,
    pub devices: Vec<Named>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Named {
    pub id: String,
    pub name: String,
}

impl Voice {
    /// Nobody hears a deafened user either.
    pub fn is_silent(&self) -> bool {
        self.mute || self.deaf
    }
}

/// What the user asks from the settings window.
#[derive(Debug)]
enum Control {
    Configure(String),
    Login,
    Logout,
}

pub struct Discord {
    endpoints: Endpoints,
    vault: Vault,
    http: reqwest::Client,
    state: watch::Sender<DiscordState>,
    /// Present while the user is logged in.
    client: Mutex<Option<Client>>,
    /// Voice settings as sent by Discord, sometimes only in part.
    raw_voice: Mutex<Value>,
    controls: mpsc::UnboundedSender<Control>,
    inbox: Mutex<Option<mpsc::UnboundedReceiver<Control>>>,
    /// One action at a time: two quick presses on "mute" must not see the same state.
    pub turn: tokio::sync::Mutex<()>,
}

impl Discord {
    pub fn new(file: PathBuf, http: reqwest::Client, endpoints: Endpoints) -> Self {
        let (controls, inbox) = mpsc::unbounded_channel();
        Self {
            endpoints,
            vault: Vault(file),
            http,
            state: watch::Sender::default(),
            client: Mutex::default(),
            raw_voice: Mutex::default(),
            controls,
            inbox: Mutex::new(Some(inbox)),
            turn: tokio::sync::Mutex::default(),
        }
    }

    pub fn state(&self) -> DiscordState {
        self.state.borrow().clone()
    }

    pub fn configure(&self, client_id: &str) -> Result<(), String> {
        let client_id = client_id.trim();
        // Discord identifiers are numbers of 17 to 20 digits.
        if !(15..=22).contains(&client_id.len()) || !client_id.bytes().all(|b| b.is_ascii_digit()) {
            return Err("Cet identifiant doit être un nombre d’environ 18 chiffres (« Identifiant du client »).".into());
        }
        self.control(Control::Configure(client_id.to_owned()));
        Ok(())
    }

    pub fn login(&self) {
        self.control(Control::Login);
    }

    pub fn logout(&self) {
        self.control(Control::Logout);
    }

    fn control(&self, control: Control) {
        let _ = self.controls.send(control); // the loop lives as long as the app
    }

    /// Sends a command. Errors are messages for the user.
    pub async fn request(&self, command: &str, arguments: Value) -> Result<Value, String> {
        let client = lock(&self.client).clone().ok_or_else(|| self.why_unavailable())?;
        client.request(command, arguments).await.map_err(|error| format!("{error:#}"))
    }

    pub async fn set_voice(&self, settings: Value) -> Result<(), String> {
        let applied = self.request("SET_VOICE_SETTINGS", settings).await?;
        self.update_voice(&applied);
        Ok(())
    }

    pub fn voice(&self) -> Result<Voice, String> {
        self.state.borrow().voice.clone().ok_or_else(|| self.why_unavailable())
    }

    fn why_unavailable(&self) -> String {
        match self.state.borrow().link {
            Link::NotConfigured => "Connecte d’abord Discord, dans les réglages de la touche.",
            Link::LoggedOut => "Discord attend ton accord, dans les réglages de la touche.",
            Link::Authorizing => "Réponds à la question affichée dans Discord.",
            Link::Offline => "Discord n’est pas ouvert.",
            Link::Connecting | Link::Connected => "Connexion à Discord en cours.",
        }
        .into()
    }

    /// Servers, or voice channels of a server.
    pub async fn servers(&self) -> Result<Vec<Named>, String> {
        Ok(named(&self.request("GET_GUILDS", json!({})).await?["guilds"], |_| true))
    }

    pub async fn voice_channels(&self, guild_id: &str) -> Result<Vec<Named>, String> {
        const VOICE: i64 = 2;
        const STAGE: i64 = 13;
        let answer = self.request("GET_CHANNELS", json!({ "guild_id": guild_id })).await?;
        Ok(named(&answer["channels"], |channel| matches!(channel["type"].as_i64(), Some(VOICE | STAGE))))
    }

    /// Waits until Discord says that the screen is shared. False if it does not in time.
    pub async fn wait_for_sharing(&self, timeout: Duration) -> bool {
        let mut states = self.state.subscribe();
        let sharing = states.wait_for(|state| state.is_sharing_screen);
        matches!(tokio::time::timeout(timeout, sharing).await, Ok(Ok(_)))
    }

    /// Sounds of the soundboard, those of Discord and of the user's servers.
    pub async fn sounds(&self) -> Result<Vec<Sound>, String> {
        let answer = self.request("GET_SOUNDBOARD_SOUNDS", json!({})).await?;
        let sounds = answer.as_array().or_else(|| answer["soundboard_sounds"].as_array()).into_iter().flatten();
        Ok(sounds
            .filter(|sound| sound["available"] != false)
            .filter_map(|sound| {
                let name = sound["name"].as_str()?;
                Some(Sound {
                    id: sound["sound_id"].as_str()?.into(),
                    name: sound["emoji_name"].as_str().map_or(name.into(), |emoji| format!("{emoji} {name}")),
                    guild_id: sound["guild_id"].as_str().unwrap_or("0").into(),
                })
            })
            .collect())
    }

    pub async fn set_person(&self, id: &str, mut settings: Value) -> Result<(), String> {
        settings["user_id"] = id.into();
        let applied = self.request("SET_USER_VOICE_SETTINGS", settings).await?;
        self.state.send_if_modified(|state| {
            let Some(person) = state.people.iter_mut().find(|person| person.id == id) else { return false };
            let before = person.clone();
            person.volume = applied["volume"].as_f64().unwrap_or(person.volume);
            person.mute = applied["mute"].as_bool().unwrap_or(person.mute);
            *person != before
        });
        Ok(())
    }

    fn update_person(&self, event: &str, data: &Value, me: &str) {
        let Some(person) = read_person(data).filter(|person| person.id != me) else { return };
        self.state.send_if_modified(|state| {
            let known = state.people.iter().position(|other| other.id == person.id);
            match (event, known) {
                ("VOICE_STATE_DELETE", Some(index)) => drop(state.people.remove(index)),
                ("VOICE_STATE_DELETE", None) => return false,
                (_, Some(index)) if state.people[index] == person => return false,
                (_, Some(index)) => state.people[index] = person,
                (_, None) => state.people.push(person),
            }
            true
        });
    }

    /// Follows the people of the channel the user is in.
    async fn follow_channel(&self, client: &Client, followed: &mut Option<String>, me: &str) -> Result<()> {
        let current = self.state.borrow().channel_id.clone();
        if *followed == current {
            return Ok(());
        }
        if let Some(previous) = followed.take() {
            for event in PEOPLE_EVENTS {
                // Discord may already have forgotten a deleted channel.
                if let Err(error) = client.unsubscribe(event, json!({ "channel_id": previous })).await {
                    log::info!("discord channel not unfollowed: {error:#}");
                }
            }
        }
        let mut people = Vec::new();
        if let Some(channel_id) = &current {
            for event in PEOPLE_EVENTS {
                client.subscribe(event, json!({ "channel_id": channel_id })).await?;
            }
            // After subscribing: nobody can slip in between.
            let channel = client.request("GET_SELECTED_VOICE_CHANNEL", json!({})).await?;
            if channel["id"].as_str() == Some(channel_id) {
                let states = channel["voice_states"].as_array().into_iter().flatten();
                people = states.filter_map(read_person).filter(|person| person.id != me).collect();
            }
        }
        self.state.send_modify(|state| state.people = people);
        *followed = current;
        Ok(())
    }

    fn set_link(&self, link: Link, error: &str) {
        self.state.send_if_modified(|state| {
            let before = state.clone();
            state.link = link;
            state.error = error.to_owned();
            if link != Link::Connected {
                state.voice = None;
                state.channel_id = None;
                state.people.clear();
                state.is_sharing_screen = false;
                state.is_camera_on = false;
            }
            *state != before
        });
    }

    fn update_voice(&self, changes: &Value) {
        let mut raw = lock(&self.raw_voice);
        merge(&mut raw, changes);
        let voice = read_voice(&raw);
        // Under the lock, so that an older state never replaces a newer one.
        self.state.send_if_modified(|state| {
            let changed = state.voice.as_ref() != Some(&voice);
            state.voice = Some(voice);
            changed
        });
    }

    fn set_channel(&self, channel_id: &Value) {
        let channel_id = channel_id.as_str().map(str::to_owned);
        self.state.send_if_modified(|state| {
            let changed = state.channel_id != channel_id;
            state.channel_id = channel_id;
            changed
        });
    }

    /// Stays connected to Discord for the life of the app.
    async fn run(&self) {
        let Some(mut inbox) = lock(&self.inbox).take() else { return };
        let mut account = self.vault.load();
        let mut wants_login = false;
        loop {
            self.state.send_modify(|state| state.client_id.clone_from(&account.client_id));
            let mut error = String::new();
            if account.client_id.is_empty() {
                self.set_link(Link::NotConfigured, "");
            } else if let Some(stream) = ipc::open(&self.endpoints.pipe).await {
                self.set_link(Link::Connecting, "");
                let session = self.session(stream, &mut account, &mut inbox, &mut wants_login).await;
                *lock(&self.client) = None;
                match session {
                    Ok(Some(control)) => {
                        self.apply(control, &mut account, &mut wants_login).await;
                        continue;
                    }
                    Ok(None) => {}
                    Err(failure) => {
                        error = format!("{failure:#}");
                        log::warn!("discord: {error}");
                    }
                }
                self.set_link(Link::Offline, &error);
            } else {
                self.set_link(Link::Offline, "");
            }

            let control = if account.client_id.is_empty() {
                inbox.recv().await
            } else {
                tokio::time::timeout(RETRY, inbox.recv()).await.unwrap_or(None)
            };
            if let Some(control) = control {
                self.apply(control, &mut account, &mut wants_login).await;
            }
        }
    }

    async fn apply(&self, control: Control, account: &mut Account, wants_login: &mut bool) {
        match control {
            Control::Configure(client_id) => {
                if account.client_id != client_id {
                    *account = Account { client_id, tokens: None };
                    self.save(account);
                }
                *wants_login = true;
            }
            Control::Login => *wants_login = true,
            Control::Logout => {
                *wants_login = false;
                if let Some(tokens) = account.tokens.take() {
                    self.save(account);
                    self.token_server(&account.client_id).revoke(&tokens).await;
                }
            }
        }
    }

    /// One connection, until Discord closes or the user changes something.
    async fn session(
        &self,
        stream: Box<dyn ipc::Stream>,
        account: &mut Account,
        inbox: &mut mpsc::UnboundedReceiver<Control>,
        wants_login: &mut bool,
    ) -> Result<Option<Control>> {
        let (client, mut notifications) = ipc::connect(stream, &account.client_id).await?;
        let mut answer = self.reuse_tokens(&client, account).await?;
        let mut error = String::new();
        let login = loop {
            if let Some(login) = answer.take() {
                break login;
            }
            if !std::mem::take(wants_login) {
                self.set_link(Link::LoggedOut, &error);
                tokio::select! {
                    control = inbox.recv() => match control {
                        Some(Control::Login) => {}
                        other => return Ok(other),
                    },
                    // Without this, a Discord closed meanwhile would go unnoticed.
                    notification = notifications.recv() => match notification {
                        Some(_) => continue,
                        None => return Ok(None),
                    },
                }
            }
            self.set_link(Link::Authorizing, "");
            match self.ask_user(&client, account).await {
                Ok(login) => answer = Some(login),
                Err(failure) => {
                    error = format!("{failure:#}");
                    log::warn!("discord login failed: {error}");
                }
            }
        };

        client.subscribe("VOICE_SETTINGS_UPDATE", json!({})).await?;
        client.subscribe("VOICE_CHANNEL_SELECT", json!({})).await?;
        let allows = |scope: &str| login.scopes.iter().any(|allowed| allowed == scope);
        let extras = [
            ("SCREENSHARE_STATE_UPDATE", allows(oauth::SCREEN_SCOPE)),
            ("VIDEO_STATE_UPDATE", allows(oauth::VIDEO_SCOPE)),
        ];
        for (event, _) in extras.iter().filter(|(_, is_allowed)| *is_allowed) {
            // Not official: only the icon would be wrong without it.
            if let Err(error) = client.subscribe(event, json!({})).await {
                log::warn!("discord does not send {event}: {error:#}");
            }
        }
        let voice = client.request("GET_VOICE_SETTINGS", json!({})).await?;
        let channel = client.request("GET_SELECTED_VOICE_CHANNEL", json!({})).await?;
        *lock(&self.raw_voice) = Value::Null;
        *lock(&self.client) = Some(client.clone());
        self.state.send_modify(|state| {
            state.user.clone_from(&login.name);
            state.can_share_screen = extras[0].1;
            state.can_use_camera = extras[1].1;
        });
        self.set_link(Link::Connected, "");
        self.update_voice(&voice);
        self.set_channel(&channel["id"]);

        let mut followed = None;
        loop {
            self.follow_channel(&client, &mut followed, &login.id).await?;
            tokio::select! {
                notification = notifications.recv() => match notification {
                    Some(Notification { event, data }) => match event.as_str() {
                        "VOICE_SETTINGS_UPDATE" => self.update_voice(&data),
                        "VOICE_CHANNEL_SELECT" => self.set_channel(&data["channel_id"]),
                        "SCREENSHARE_STATE_UPDATE" => {
                            self.state.send_modify(|state| state.is_sharing_screen = data["active"] == true);
                        }
                        "VIDEO_STATE_UPDATE" => {
                            self.state.send_modify(|state| state.is_camera_on = data["active"] == true);
                        }
                        event => self.update_person(event, &data, &login.id),
                    },
                    None => return Ok(None),
                },
                control = inbox.recv() => match control {
                    Some(Control::Login) => {
                        let state = self.state();
                        if !(state.can_share_screen && state.can_use_camera) {
                            // Logged in before these permissions existed: ask again, with them.
                            account.tokens = None;
                            return Ok(Some(Control::Login));
                        }
                    }
                    other => return Ok(other),
                },
            }
        }
    }

    /// Logs in with the saved tokens. None when the user must be asked again.
    async fn reuse_tokens(&self, client: &Client, account: &mut Account) -> Result<Option<Login>> {
        let Some(tokens) = account.tokens.clone() else { return Ok(None) };
        if !tokens.is_old() {
            match authenticate(client, &tokens.access).await {
                Ok(user) => return Ok(Some(user)),
                Err(error) if is_refused(&error) => {}
                Err(error) => return Err(error),
            }
        }
        match self.token_server(&account.client_id).renew(&tokens).await {
            Ok(renewed) => {
                let access = renewed.access.clone();
                account.tokens = Some(renewed);
                self.save(account); // the previous refresh token no longer works
                match authenticate(client, &access).await {
                    Ok(user) => return Ok(Some(user)),
                    Err(error) if is_refused(&error) => {}
                    Err(error) => return Err(error),
                }
            }
            // Without Internet, the current token may still be good for a while.
            Err(error) if error.downcast_ref::<reqwest::Error>().is_some() => {
                return match authenticate(client, &tokens.access).await {
                    Ok(user) => Ok(Some(user)),
                    Err(_) => Err(error),
                };
            }
            Err(error) => log::warn!("discord tokens not renewed: {error:#}"),
        }
        account.tokens = None;
        self.save(account);
        Ok(None)
    }

    async fn ask_user(&self, client: &Client, account: &mut Account) -> Result<Login> {
        let tokens = oauth::authorize(client, &self.token_server(&account.client_id)).await?;
        let user = authenticate(client, &tokens.access).await?;
        account.tokens = Some(tokens);
        self.save(account);
        Ok(user)
    }

    fn save(&self, account: &Account) {
        if let Err(error) = self.vault.save(account) {
            log::error!("discord account not saved: {error:#}");
        }
    }

    fn token_server<'a>(&'a self, client_id: &'a str) -> TokenServer<'a> {
        TokenServer { http: &self.http, base: &self.endpoints.api, client_id }
    }
}

/// Starts the connection, and keeps the keys and the editor up to date.
pub fn start(core: &Arc<Core>) {
    let runner = Arc::clone(core);
    tokio::spawn(async move { runner.discord().run().await });

    let core = Arc::clone(core);
    let mut states = core.discord().state.subscribe();
    let mut events = core.subscribe();
    tokio::spawn(async move {
        loop {
            tokio::select! {
                changed = states.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    core.publish_discord();
                }
                event = events.recv() => match event {
                    Ok(Event::State { .. }) | Err(RecvError::Lagged(_)) => {}
                    Ok(_) => continue,
                    Err(RecvError::Closed) => return,
                },
            }
            let state = core.discord().state();
            let profile = core.state().profile;
            let keys = profile.pages.iter().flat_map(|page| page.keys.values());
            core.show(keys.filter(|key| is_discord(key)).map(|key| display(key, &state)).collect());
        }
    });
}

fn is_discord(key: &Key) -> bool {
    key.action_id.starts_with(builtin::DISCORD_PREFIX)
}

async fn authenticate(client: &Client, token: &str) -> Result<Login> {
    let answer = client.request("AUTHENTICATE", json!({ "access_token": token })).await?;
    let user = &answer["user"];
    let name = user["global_name"].as_str().or(user["username"].as_str()).context("Réponse inattendue de Discord")?;
    let scopes = answer["scopes"].as_array().into_iter().flatten();
    Ok(Login {
        id: user["id"].as_str().unwrap_or_default().to_owned(),
        name: name.to_owned(),
        scopes: scopes.filter_map(|scope| scope.as_str().map(str::to_owned)).collect(),
    })
}

fn is_refused(error: &anyhow::Error) -> bool {
    error.downcast_ref::<RpcError>().is_some_and(|error| error.code == ipc::TOKEN_REFUSED || error.code == 5000)
}

fn named(list: &Value, keep: impl Fn(&Value) -> bool) -> Vec<Named> {
    let items = list.as_array().into_iter().flatten().filter(|item| keep(item));
    items
        .filter_map(|item| Some(Named { id: item["id"].as_str()?.into(), name: item["name"].as_str()?.into() }))
        .collect()
}

fn read_person(data: &Value) -> Option<Person> {
    let user = &data["user"];
    let names = [&data["nick"], &user["global_name"], &user["username"]];
    Some(Person {
        id: user["id"].as_str()?.into(),
        name: names.into_iter().find_map(Value::as_str)?.into(),
        volume: data["volume"].as_f64().unwrap_or(100.0),
        mute: data["mute"].as_bool().unwrap_or_default(),
    })
}

fn read_voice(raw: &Value) -> Voice {
    let audio = |value: &Value| Audio {
        volume: value["volume"].as_f64().unwrap_or_default(),
        device_id: value["device_id"].as_str().unwrap_or_default().into(),
        devices: named(&value["available_devices"], |_| true),
    };
    Voice {
        mute: raw["mute"].as_bool().unwrap_or_default(),
        deaf: raw["deaf"].as_bool().unwrap_or_default(),
        push_to_talk: raw["mode"]["type"] == "PUSH_TO_TALK",
        input: audio(&raw["input"]),
        output: audio(&raw["output"]),
    }
}

fn merge(target: &mut Value, changes: &Value) {
    match (target, changes) {
        (Value::Object(target), Value::Object(changes)) => {
            for (name, value) in changes {
                merge(target.entry(name.clone()).or_insert(Value::Null), value);
            }
        }
        (target, changes) => *target = changes.clone(),
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(all(test, windows))]
mod tests;
