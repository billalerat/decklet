//! Runs against a fake Discord: same pipe, same frames, same login.

use std::collections::HashMap;

use axum::{Form, Json, Router, extract::State, http::StatusCode, routing::post};
use base64::{Engine, prelude::BASE64_URL_SAFE_NO_PAD};
use sha2::{Digest, Sha256};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::windows::named_pipe::{NamedPipeServer, ServerOptions},
};
use uuid::Uuid;

use super::*;
use crate::model::{Command, KeyPatch, Position};

const CLIENT_ID: &str = "123456789012345678";

#[derive(Default)]
struct World {
    challenge: String,
    /// Access tokens accepted by the app.
    valid: Vec<String>,
    refreshes: usize,
    questions: usize,
    /// Message of the refusal.
    refuse_user: Option<&'static str>,
    refuse_refresh: bool,
    refuse_extras: bool,
    scopes: Value,
    volumes: HashMap<String, Value>,
    voice: Value,
    channel: Value,
    calls: Vec<Value>,
}

type Shared = Arc<Mutex<World>>;

struct Bench {
    folder: tempfile::TempDir,
    world: Shared,
    endpoints: Endpoints,
    app: tokio::task::JoinHandle<()>,
}

async fn bench() -> Bench {
    let world = Shared::default();
    lock(&world).voice = json!({
        "mute": false, "deaf": false, "mode": { "type": "VOICE_ACTIVITY" },
        "input": { "volume": 50.0, "device_id": "default", "available_devices": [{ "id": "default", "name": "Défaut" }, { "id": "m2", "name": "Micro 2" }] },
        "output": { "volume": 195.0, "device_id": "default", "available_devices": [{ "id": "default", "name": "Défaut" }] },
    });
    let router = Router::new().route("/oauth2/token", post(token)).with_state(Arc::clone(&world));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let api = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await });
    let pipe = format!("decklet-test-{}-", Uuid::new_v4());
    let app = open_app(&pipe, &world);
    Bench { folder: tempfile::tempdir().unwrap(), world, endpoints: Endpoints { pipe, api }, app }
}

/// Starts the fake app. Aborting the task closes it.
fn open_app(pipe: &str, world: &Shared) -> tokio::task::JoinHandle<()> {
    let (name, world) = (format!(r"\\.\pipe\{pipe}0"), Arc::clone(world));
    let mut server = ServerOptions::new().create(&name).unwrap();
    tokio::spawn(async move {
        let mut clients = tokio::task::JoinSet::new();
        loop {
            server.connect().await.unwrap();
            let next = ServerOptions::new().create(&name).unwrap();
            clients.spawn(serve(std::mem::replace(&mut server, next), Arc::clone(&world)));
        }
    })
}

async fn token(State(world): State<Shared>, Form(form): Form<HashMap<String, String>>) -> (StatusCode, Json<Value>) {
    let mut world = lock(&world);
    let refused = |error: &str| (StatusCode::BAD_REQUEST, Json(json!({ "error": error })));
    assert_eq!(form["client_id"], CLIENT_ID);
    assert!(!form.contains_key("client_secret"));
    if form["grant_type"] == "refresh_token" {
        world.refreshes += 1;
        if world.refuse_refresh {
            return refused("invalid_grant");
        }
    } else {
        let proof = BASE64_URL_SAFE_NO_PAD.encode(Sha256::digest(&form["code_verifier"]));
        if form["code"] != "the-code" || proof != world.challenge || form["redirect_uri"] != "http://localhost" {
            return refused("invalid_grant");
        }
    }
    let access = Uuid::new_v4().to_string();
    world.valid = vec![access.clone()];
    (StatusCode::OK, Json(json!({ "access_token": access, "refresh_token": "refresh", "expires_in": 604_800 })))
}

async fn serve(mut pipe: NamedPipeServer, world: Shared) {
    let mut subscriptions: Vec<String> = Vec::new();
    while let Some((code, message)) = read(&mut pipe).await {
        if code == 0 {
            if message["client_id"] != CLIENT_ID {
                return write(&mut pipe, 2, &json!({ "code": 4000, "message": "Invalid Client ID" })).await;
            }
            write(&mut pipe, 1, &json!({ "cmd": "DISPATCH", "evt": "READY", "data": {} })).await;
            continue;
        }
        let (command, args) = (message["cmd"].as_str().unwrap(), &message["args"]);
        let mut event = None;
        let answer = {
            let mut world = lock(&world);
            if !matches!(command, "AUTHENTICATE" | "SUBSCRIBE" | "UNSUBSCRIBE") {
                world.calls.push(json!({ command: args }));
            }
            match command {
                "AUTHORIZE" => {
                    world.questions += 1;
                    world.challenge = args["code_challenge"].as_str().unwrap().into();
                    let extras = args["scopes"].as_array().unwrap().iter().any(|scope| scope == "rpc.video.write");
                    if world.refuse_extras && extras {
                        world.refuse_user = Some("OAuth2 Error: invalid_scope");
                    } else if world.refuse_extras {
                        world.refuse_user = None;
                    }
                    world.scopes = args["scopes"].clone();
                    world.refuse_user.map_or(Ok(json!({ "code": "the-code" })), |reason| Err((5000, reason)))
                }
                "AUTHENTICATE" => {
                    let is_valid = world.valid.iter().any(|token| args["access_token"] == *token);
                    if is_valid { Ok(json!({ "user": { "id": "me", "username": "len" }, "scopes": world.scopes })) } else { Err((4009, "Invalid token")) }
                }
                "SUBSCRIBE" => {
                    subscriptions.push(message["evt"].as_str().unwrap().into());
                    Ok(json!({}))
                }
                "GET_VOICE_SETTINGS" => Ok(world.voice.clone()),
                "SET_VOICE_SETTINGS" => {
                    merge(&mut world.voice, args);
                    event = Some(("VOICE_SETTINGS_UPDATE", world.voice.clone()));
                    Ok(world.voice.clone())
                }
                "UNSUBSCRIBE" => Ok(json!({})),
                "GET_SELECTED_VOICE_CHANNEL" => Ok(json!({ "id": world.channel, "voice_states": [
                    { "user": { "id": "me", "username": "len" }, "volume": 100, "mute": false },
                    { "user": { "id": "u1", "username": "ana" }, "nick": "Ana", "volume": 110, "mute": false },
                ] })),
                "SET_USER_VOICE_SETTINGS" => {
                    let id = args["user_id"].as_str().unwrap().to_owned();
                    let known = world.volumes.entry(id).or_insert(json!({ "volume": 110, "mute": false }));
                    merge(known, args);
                    Ok(known.clone())
                }
                "TOGGLE_SCREENSHARE" => {
                    event = Some(("SCREENSHARE_STATE_UPDATE", json!({ "active": args["pid"].is_null() })));
                    Ok(Value::Null)
                }
                "GET_SOUNDBOARD_SOUNDS" => Ok(json!([
                    { "sound_id": "s1", "name": "quack", "emoji_name": "🦆", "guild_id": "0", "available": true },
                    { "sound_id": "s2", "name": "hidden", "available": false },
                ])),
                "PLAY_SOUNDBOARD_SOUND" => Ok(Value::Null),
                "SELECT_VOICE_CHANNEL" => {
                    if !world.channel.is_null() && !args["channel_id"].is_null() && args["force"] != true {
                        Err((5003, "force required"))
                    } else {
                        world.channel = args["channel_id"].clone();
                        event = Some(("VOICE_CHANNEL_SELECT", json!({ "channel_id": world.channel })));
                        Ok(Value::Null)
                    }
                }
                "GET_GUILDS" => Ok(json!({ "guilds": [{ "id": "g1", "name": "Serveur" }] })),
                "GET_CHANNELS" => Ok(json!({ "channels": [
                    { "id": "t1", "name": "texte", "type": 0 }, { "id": "v1", "name": "Vocal", "type": 2 },
                ] })),
                other => panic!("unexpected {other}"),
            }
        };
        let nonce = &message["nonce"];
        let reply = match answer {
            Ok(data) => json!({ "cmd": command, "nonce": nonce, "data": data }),
            Err((code, text)) => {
                json!({ "cmd": command, "nonce": nonce, "evt": "ERROR", "data": { "code": code, "message": text } })
            }
        };
        write(&mut pipe, 1, &reply).await;
        if let Some((name, data)) = event.filter(|(name, _)| subscriptions.iter().any(|known| known == name)) {
            write(&mut pipe, 1, &json!({ "cmd": "DISPATCH", "evt": name, "data": data })).await;
        }
    }
}

async fn read(pipe: &mut NamedPipeServer) -> Option<(u32, Value)> {
    let code = pipe.read_u32_le().await.ok()?;
    let mut data = vec![0; pipe.read_u32_le().await.ok()? as usize];
    pipe.read_exact(&mut data).await.ok()?;
    Some((code, serde_json::from_slice(&data).unwrap()))
}

async fn write(pipe: &mut NamedPipeServer, code: u32, payload: &Value) {
    let data = serde_json::to_vec(payload).unwrap();
    let _ = pipe.write_u32_le(code).await;
    let _ = pipe.write_u32_le(data.len() as u32).await;
    let _ = pipe.write_all(&data).await;
}

impl Bench {
    fn core(&self) -> Arc<Core> {
        let core = Core::open_with(self.folder.path().into(), self.endpoints.clone()).unwrap();
        start(&core);
        core
    }

    fn calls(&self) -> Vec<Value> {
        std::mem::take(&mut lock(&self.world).calls)
    }
}

async fn wait(core: &Core, label: &str, check: impl Fn(&DiscordState) -> bool) {
    for _ in 0..800 {
        if check(&core.discord().state()) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("{label}: {:?}", core.discord().state());
}

async fn connected(core: &Core) {
    wait(core, "connected", |state| state.link == Link::Connected && state.voice.is_some()).await;
}

/// Places a Discord key, presses it, and returns the message.
async fn press(core: &Core, action: &str, settings: Value) -> Result<String, String> {
    let (page_id, position) = (core.state().active_page_id, Position { column: 0, row: 0 });
    core.dispatch(Command::KeyAssign { page_id, position, action_id: action.into() }).unwrap();
    let patch = KeyPatch { settings: settings.as_object().cloned(), ..KeyPatch::default() };
    core.dispatch(Command::KeyUpdate { page_id, position, patch }).unwrap();
    core.run_key(page_id, position).await
}

#[tokio::test]
async fn asks_once_then_remembers() {
    let bench = bench().await;
    let core = bench.core();
    wait(&core, "not configured", |state| state.link == Link::NotConfigured).await;
    assert!(press(&core, builtin::DISCORD_MUTE, json!({})).await.unwrap_err().contains("Connecte"));
    assert!(core.discord().configure("abc").is_err());
    core.discord().configure(CLIENT_ID).unwrap();
    connected(&core).await;
    assert_eq!(core.discord().state().user, "len");

    let again = bench.core();
    connected(&again).await;
    assert_eq!(lock(&bench.world).questions, 1);

    // The saved token was revoked: it is renewed without asking.
    lock(&bench.world).valid.clear();
    connected(&bench.core()).await;
    assert_eq!(lock(&bench.world).refreshes, 1);
    assert_eq!(lock(&bench.world).questions, 1);

    // And when even that is refused, the user decides when to try again.
    lock(&bench.world).valid.clear();
    lock(&bench.world).refuse_refresh = true;
    let last = bench.core();
    wait(&last, "logged out", |state| state.link == Link::LoggedOut).await;
    assert_eq!(lock(&bench.world).questions, 1);
    last.discord().login();
    connected(&last).await;
    last.discord().logout();
    wait(&last, "logged out by the user", |state| state.link == Link::LoggedOut).await;
}

#[tokio::test]
async fn explains_refusals() {
    let bench = bench().await;
    let core = bench.core();
    let reasons = [
        (r#"OAuth2 Error: invalid_request: Missing "redirect_uri" in request."#, "Ajouter Redirect"),
        ("OAuth2 Error: access_denied", "refusé"),
    ];
    for (reason, expected) in reasons {
        lock(&bench.world).refuse_user = Some(reason);
        core.discord().configure(CLIENT_ID).unwrap();
        wait(&core, expected, |state| state.link == Link::LoggedOut && state.error.contains(expected)).await;
    }
    core.discord().configure("999999999999999999").unwrap();
    wait(&core, "unknown application", |state| state.error.contains("identifiant")).await;
}

#[tokio::test]
async fn controls_the_voice() {
    let bench = bench().await;
    let core = bench.core();
    core.discord().configure(CLIENT_ID).unwrap();
    connected(&core).await;
    bench.calls();

    press(&core, builtin::DISCORD_DEAFEN, json!({ "mode": "toggle" })).await.unwrap();
    assert!(core.discord().voice().unwrap().deaf);
    assert_eq!(press(&core, builtin::DISCORD_MUTE, json!({ "mode": "toggle" })).await.unwrap(), "Micro activé.");
    let voice = core.discord().voice().unwrap();
    assert!(!voice.deaf && !voice.mute, "the microphone also brings the sound back");
    press(&core, builtin::DISCORD_MUTE, json!({ "mode": "on" })).await.unwrap();
    press(&core, builtin::DISCORD_MUTE, json!({ "mode": "on" })).await.unwrap();
    assert!(core.discord().voice().unwrap().mute);

    bench.calls();
    let up = json!({ "target": "output", "change": "up", "amount": 10 });
    assert_eq!(press(&core, builtin::DISCORD_VOLUME, up).await.unwrap(), "Volume : 200 %.");
    let set = json!({ "target": "input", "change": "set", "amount": 150 });
    assert_eq!(press(&core, builtin::DISCORD_VOLUME, set).await.unwrap(), "Volume : 100 %.");
    press(&core, builtin::DISCORD_VOICE_MODE, json!({ "mode": "toggle" })).await.unwrap();
    press(&core, builtin::DISCORD_DEVICE, json!({ "target": "input", "deviceId": "m2" })).await.unwrap();
    assert!(press(&core, builtin::DISCORD_DEVICE, json!({ "target": "output", "deviceId": "m2" })).await.is_err());
    let set = |args: Value| json!({ "SET_VOICE_SETTINGS": args });
    let expected = [
        set(json!({ "output": { "volume": 200.0 } })),
        set(json!({ "input": { "volume": 100.0 } })),
        set(json!({ "mode": { "type": "PUSH_TO_TALK" } })),
        set(json!({ "input": { "device_id": "m2" } })),
    ];
    assert_eq!(bench.calls(), expected);
}

#[tokio::test]
async fn joins_and_leaves_channels() {
    let bench = bench().await;
    let core = bench.core();
    core.discord().configure(CLIENT_ID).unwrap();
    connected(&core).await;
    let servers = core.discord().servers().await.unwrap();
    let channels = core.discord().voice_channels(&servers[0].id).await.unwrap();
    assert_eq!((channels.len(), channels[0].name.as_str()), (1, "Vocal"));

    let join = |id: &str| json!({ "mode": "join", "channelId": id });
    assert!(press(&core, builtin::DISCORD_CHANNEL, json!({ "mode": "leave" })).await.is_err());
    press(&core, builtin::DISCORD_CHANNEL, join("v1")).await.unwrap();
    wait(&core, "in v1", |state| state.channel_id.as_deref() == Some("v1")).await;
    press(&core, builtin::DISCORD_CHANNEL, join("v2")).await.unwrap();
    wait(&core, "moved to v2", |state| state.channel_id.as_deref() == Some("v2")).await;
    assert_eq!(press(&core, builtin::DISCORD_CHANNEL, join("v2")).await.unwrap(), "Salon quitté.");
    wait(&core, "left", |state| state.channel_id.is_none()).await;
}

#[tokio::test]
async fn changes_the_volume_of_one_person() {
    let bench = bench().await;
    let core = bench.core();
    core.discord().configure(CLIENT_ID).unwrap();
    connected(&core).await;
    let ana = |change: &str| json!({ "personId": "u1", "personName": "Ana", "change": change, "amount": 100 });
    let absent = press(&core, builtin::DISCORD_PERSON, ana("up")).await.unwrap_err();
    assert_eq!(absent, "Ana n’est pas dans ton salon vocal.");

    press(&core, builtin::DISCORD_CHANNEL, json!({ "mode": "join", "channelId": "v1" })).await.unwrap();
    wait(&core, "ana, but not me", |state| state.people.len() == 1 && state.people[0].name == "Ana").await;
    assert_eq!(press(&core, builtin::DISCORD_PERSON, ana("up")).await.unwrap(), "Ana : 200 %.");
    assert_eq!(press(&core, builtin::DISCORD_PERSON, ana("down")).await.unwrap(), "Ana : 100 %.");
    assert_eq!(press(&core, builtin::DISCORD_PERSON, ana("mute")).await.unwrap(), "Ana : son coupé.");
    assert_eq!(press(&core, builtin::DISCORD_PERSON, ana("mute")).await.unwrap(), "Ana : son activé.");

    press(&core, builtin::DISCORD_CHANNEL, json!({ "mode": "leave" })).await.unwrap();
    wait(&core, "nobody", |state| state.people.is_empty()).await;
}

#[tokio::test]
async fn shares_the_screen_and_plays_sounds() {
    let bench = bench().await;
    let core = bench.core();
    core.discord().configure(CLIENT_ID).unwrap();
    connected(&core).await;
    let ask = json!({ "source": "ask" });
    assert!(press(&core, builtin::DISCORD_SCREEN, ask.clone()).await.unwrap_err().contains("salon vocal"));
    press(&core, builtin::DISCORD_CHANNEL, json!({ "mode": "join", "channelId": "v1" })).await.unwrap();
    wait(&core, "in v1", |state| state.channel_id.is_some()).await;
    press(&core, builtin::DISCORD_SCREEN, ask.clone()).await.unwrap();
    wait(&core, "sharing", |state| state.is_sharing_screen).await;
    assert_eq!(press(&core, builtin::DISCORD_SCREEN, ask).await.unwrap(), "Partage arrêté.");

    let sounds = core.discord().sounds().await.unwrap();
    assert_eq!((sounds.len(), sounds[0].name.as_str()), (1, "🦆 quack"));
    press(&core, builtin::DISCORD_SOUND, json!({ "soundId": "s1", "guildId": "0" })).await.unwrap();
    let expected = json!({ "PLAY_SOUNDBOARD_SOUND": { "guild_id": "0", "sound_id": "s1" } });
    assert!(bench.calls().contains(&expected));
}

#[tokio::test]
async fn works_without_the_extra_permissions() {
    let bench = bench().await;
    lock(&bench.world).refuse_extras = true;
    let core = bench.core();
    core.discord().configure(CLIENT_ID).unwrap();
    connected(&core).await;
    assert!(!core.discord().state().can_share_screen);
    press(&core, builtin::DISCORD_MUTE, json!({ "mode": "on" })).await.unwrap();
    assert!(press(&core, builtin::DISCORD_SCREEN, json!({})).await.unwrap_err().contains("Autoriser"));

    // Allowed later: one click asks again, with everything.
    lock(&bench.world).refuse_extras = false;
    core.discord().login();
    wait(&core, "allowed", |state| state.link == Link::Connected && state.can_share_screen).await;
}

#[tokio::test]
async fn follows_discord_closing_and_opening() {
    let bench = bench().await;
    let core = bench.core();
    core.discord().configure(CLIENT_ID).unwrap();
    connected(&core).await;
    let _ = press(&core, builtin::DISCORD_MUTE, json!({ "mode": "on" })).await;
    let image = |core: &Core| core.presentation().displays.first().map(|display| (display.symbol, display.light));
    tokio::time::sleep(Duration::from_millis(50)).await;
    let muted = image(&core);
    assert!(muted.is_some());

    bench.app.abort();
    wait(&core, "offline", |state| state.link == Link::Offline).await;
    assert!(press(&core, builtin::DISCORD_MUTE, json!({})).await.unwrap_err().contains("pas ouvert"));
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_ne!(image(&core), muted, "the key no longer claims to know");

    let _app = open_app(&bench.endpoints.pipe, &bench.world);
    connected(&core).await;
    assert_eq!(lock(&bench.world).questions, 1);
}
