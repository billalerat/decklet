//! Speaks the protocol of the SDK over a real socket, in the place of a plugin.

use futures_util::{SinkExt, StreamExt};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async, tungstenite::Message};

use super::*;
use crate::model::{Command, DeckInput, KeyPatch};

type Socket = WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>;

const COUNT: &str = "com.test.fake.count";
const TOGGLE: &str = "com.test.fake.toggle";
const OTHER: &str = "com.test.other.a";

/// Keeps the address of the plugin page, which holds its registration identifier.
#[derive(Default, Clone)]
struct Pages(Arc<Mutex<HashMap<String, String>>>);

impl PageOpener for Pages {
    fn open(&self, label: &str, url: &str) -> Result<()> {
        self.0.lock().unwrap().insert(label.into(), url.into());
        Ok(())
    }
    fn close(&self, label: &str) {
        self.0.lock().unwrap().remove(label);
    }
}

struct Bench {
    _folder: tempfile::TempDir,
    core: Arc<Core>,
    host: Arc<PluginHost>,
    pages: Pages,
}

async fn bench() -> Bench {
    let folder = tempfile::tempdir().unwrap();
    let write = |id: &str, actions: &str| {
        let root = folder.path().join("plugins").join(format!("{id}.sdPlugin"));
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("app.html"), "<p>app</p>").unwrap();
        fs::write(root.join("inspector.html"), "<p>inspector</p>").unwrap();
        fs::write(root.join("on.svg"), "<svg/>").unwrap();
        let manifest = format!(
            r#"{{"UUID":"{id}","Name":"{id}","CodePath":"app.html","PropertyInspectorPath":"inspector.html","Actions":[{actions}]}}"#
        );
        fs::write(root.join("manifest.json"), manifest).unwrap();
    };
    write(
        "com.test.fake",
        r#"{"UUID":"com.test.fake.count","Name":"Count","States":[{"Title":"-"}]},
           {"UUID":"com.test.fake.toggle","Name":"Toggle","States":[{"Title":"off"},{"Title":"on","Image":"on"}]}"#,
    );
    write("com.test.other", r#"{"UUID":"com.test.other.a","Name":"Other"}"#);
    let core = Core::open(folder.path().join("config")).unwrap();
    let pages = Pages::default();
    let folders =
        Folders { bundled: None, user: folder.path().join("plugins"), logs: folder.path().join("logs") };
    let host = PluginHost::start(Arc::clone(&core), folders, Box::new(pages.clone())).await.unwrap();
    Bench { _folder: folder, core, host, pages }
}

impl Bench {
    fn session(&self, plugin: &str) -> Uuid {
        self.host.lock().plugins[plugin].session
    }

    async fn register(&self, event: &str, session: Uuid) -> Socket {
        let (mut socket, _) = connect_async(format!("ws://127.0.0.1:{}", self.host.port())).await.unwrap();
        say(&mut socket, json!({ "event": event, "uuid": session.to_string() })).await;
        socket
    }

    /// Connects as a plugin, once its page was opened.
    async fn plugin(&self, id: &str) -> Socket {
        for _ in 0..100 {
            let session = self.session(id).to_string();
            if self.pages.0.lock().unwrap().values().any(|url| url.contains(&session)) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let mut socket = self.register("registerPlugin", self.session(id)).await;
        hear(&mut socket, "deviceDidConnect").await;
        socket
    }

    fn place(&self, action: &str, column: u8) -> (Uuid, Position) {
        let position = Position { column, row: 0 };
        let page_id = self.core.state().active_page_id;
        self.core.dispatch(Command::KeyAssign { page_id, position, action_id: action.into() }).unwrap();
        (self.core.state().profile.page(page_id).unwrap().keys[&position].id, position)
    }

    fn press(&self, position: Position) {
        let page_id = self.core.state().active_page_id;
        self.core.handle_input(DeckInput::KeyDown { page_id, position });
        self.core.handle_input(DeckInput::KeyUp { page_id, position });
    }

    async fn shows(&self, key: Uuid, check: impl Fn(&Display) -> bool) {
        for _ in 0..200 {
            if self.core.presentation().displays.iter().any(|display| display.key_id == key && check(display)) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("not shown: {:?}", self.core.presentation().displays);
    }
}

async fn say(socket: &mut Socket, message: Value) {
    socket.send(Message::text(message.to_string())).await.unwrap();
}

/// The next message, which must be this event.
async fn hear(socket: &mut Socket, event: &str) -> Value {
    let next = tokio::time::timeout(Duration::from_secs(3), socket.next()).await;
    let next = next.unwrap_or_else(|_| panic!("no {event}")).unwrap().unwrap();
    let message: Value = serde_json::from_str(next.to_text().unwrap()).unwrap();
    assert_eq!(message["event"], event, "{message}");
    message
}

#[tokio::test]
async fn follows_the_life_of_a_key() {
    let bench = bench().await;
    let (key, position) = bench.place(COUNT, 0);
    let mut plugin = bench.plugin("com.test.fake").await;
    let appear = hear(&mut plugin, "willAppear").await;
    assert_eq!((&appear["context"], &appear["action"]), (&json!(key), &json!(COUNT)));
    assert_eq!(appear["payload"]["coordinates"], json!({ "column": 0, "row": 0 }));
    assert!(appear["payload"].get("state").is_none(), "only for actions with several states");

    bench.press(position);
    hear(&mut plugin, "keyDown").await;
    hear(&mut plugin, "keyUp").await;

    // Moving, and changing page: the key leaves one place for another.
    let page_id = bench.core.state().active_page_id;
    let to = Position { column: 2, row: 1 };
    bench.core.dispatch(Command::KeyMove { page_id, from: position, to }).unwrap();
    hear(&mut plugin, "willDisappear").await;
    assert_eq!(hear(&mut plugin, "willAppear").await["payload"]["coordinates"], json!({ "column": 2, "row": 1 }));
    bench.core.dispatch(Command::PageCreate).unwrap();
    hear(&mut plugin, "willDisappear").await;
    bench.core.dispatch(Command::PageActivate { page_id }).unwrap();
    hear(&mut plugin, "willAppear").await;

    let patch = KeyPatch { title: Some("Mine".into()), ..KeyPatch::default() };
    bench.core.dispatch(Command::KeyUpdate { page_id, position: to, patch }).unwrap();
    assert_eq!(hear(&mut plugin, "titleParametersDidChange").await["payload"]["title"], "Mine");
}

#[tokio::test]
async fn shows_titles_and_images() {
    let bench = bench().await;
    let (key, _) = bench.place(COUNT, 0);
    let mut plugin = bench.plugin("com.test.fake").await;
    bench.shows(key, |display| display.title == "-").await;
    say(&mut plugin, json!({ "event": "setTitle", "context": key, "payload": { "title": 5 } })).await;
    bench.shows(key, |display| display.title == "5").await;
    say(&mut plugin, json!({ "event": "setImage", "context": key, "payload": { "image": "on.svg" } })).await;
    bench.shows(key, |display| display.image.as_ref().is_some_and(|image| image.starts_with("data:image/svg"))).await;
    say(&mut plugin, json!({ "event": "setTitle", "context": key, "payload": {} })).await;
    say(&mut plugin, json!({ "event": "setImage", "context": key, "payload": {} })).await;
    bench.shows(key, |display| display.title == "-" && display.image.is_none()).await;
}

#[tokio::test]
async fn toggles_and_sets_states() {
    let bench = bench().await;
    let (key, position) = bench.place(TOGGLE, 0);
    let mut plugin = bench.plugin("com.test.fake").await;
    assert_eq!(hear(&mut plugin, "willAppear").await["payload"]["state"], 0);
    bench.press(position);
    assert_eq!(hear(&mut plugin, "keyDown").await["payload"]["state"], 0);
    hear(&mut plugin, "keyUp").await;
    bench.shows(key, |display| display.title == "on" && display.image.is_some()).await;
    say(&mut plugin, json!({ "event": "setState", "context": key, "payload": { "state": 9 } })).await;
    say(&mut plugin, json!({ "event": "setState", "context": key, "payload": { "state": 0 } })).await;
    bench.shows(key, |display| display.title == "off").await;
}

#[tokio::test]
async fn shares_settings_between_plugin_and_inspector() {
    let bench = bench().await;
    let (key, _) = bench.place(COUNT, 0);
    let mut plugin = bench.plugin("com.test.fake").await;
    hear(&mut plugin, "willAppear").await;

    let url = bench.host.open_inspector(key).unwrap();
    let page = reqwest::get(&url).await.unwrap().text().await.unwrap();
    assert!(page.starts_with("<p>inspector</p>") && page.contains("registerPropertyInspector"));
    let session: Uuid = url.split('/').nth(4).unwrap().parse().unwrap();
    let mut inspector = bench.register("registerPropertyInspector", session).await;
    assert_eq!(hear(&mut plugin, "propertyInspectorDidAppear").await["context"], json!(key));

    let settings = json!({ "step": 2 });
    say(&mut inspector, json!({ "event": "setSettings", "context": session, "payload": settings })).await;
    assert_eq!(hear(&mut plugin, "didReceiveSettings").await["payload"]["settings"], settings);
    say(&mut plugin, json!({ "event": "getSettings", "context": key, "id": "42" })).await;
    let answer = hear(&mut plugin, "didReceiveSettings").await;
    assert_eq!((&answer["id"], &answer["payload"]["settings"]), (&json!("42"), &settings));
    say(&mut plugin, json!({ "event": "setSettings", "context": key, "payload": { "step": 3 } })).await;
    assert_eq!(hear(&mut inspector, "didReceiveSettings").await["payload"]["settings"]["step"], 3);

    say(&mut inspector, json!({ "event": "setGlobalSettings", "context": session, "payload": { "token": "x" } })).await;
    assert_eq!(hear(&mut plugin, "didReceiveGlobalSettings").await["payload"]["settings"]["token"], "x");
    say(&mut inspector, json!({ "event": "getGlobalSettings", "context": session })).await;
    assert_eq!(hear(&mut inspector, "didReceiveGlobalSettings").await["payload"]["settings"]["token"], "x");

    say(&mut inspector, json!({ "event": "sendToPlugin", "action": COUNT, "context": session, "payload": [1] })).await;
    let message = hear(&mut plugin, "sendToPlugin").await;
    assert_eq!((&message["context"], &message["payload"]), (&json!(key), &json!([1])));
    say(&mut plugin, json!({ "event": "sendToPropertyInspector", "context": key, "payload": "hi" })).await;
    assert_eq!(hear(&mut inspector, "sendToPropertyInspector").await["payload"], "hi");

    drop(inspector);
    hear(&mut plugin, "propertyInspectorDidDisappear").await;
    assert_eq!(reqwest::get(&url).await.unwrap().status(), 404, "a closed page cannot be used again");
}

#[tokio::test]
async fn keeps_strangers_and_other_plugins_out() {
    let bench = bench().await;
    let (key, _) = bench.place(COUNT, 0);
    let mut stranger = bench.register("registerPlugin", Uuid::new_v4()).await;
    assert!(!matches!(stranger.next().await, Some(Ok(Message::Text(_)))));

    let mut other = bench.plugin("com.test.other").await;
    say(&mut other, json!({ "event": "setTitle", "context": key, "payload": { "title": "stolen" } })).await;
    say(&mut other, json!({ "event": "setSettings", "context": key, "payload": { "stolen": true } })).await;
    let (own, _) = bench.place(OTHER, 1);
    hear(&mut other, "willAppear").await;
    say(&mut other, json!({ "event": "setTitle", "context": own, "payload": { "title": "mine" } })).await;
    bench.shows(own, |display| display.title == "mine").await;
    bench.shows(key, |display| display.title == "-").await;
    assert!(bench.core.key(key).unwrap().settings.is_empty());
}

#[tokio::test]
async fn reports_silent_plugins_and_uninstalled_actions() {
    let bench = bench().await;
    let (key, position) = bench.place(COUNT, 0);
    tokio::time::sleep(Duration::from_millis(50)).await;
    let mut events = bench.core.subscribe();
    let mut alert = async || loop {
        let event = tokio::time::timeout(Duration::from_secs(3), events.recv()).await.unwrap().unwrap();
        if let Event::Feedback { key_id, outcome: Outcome::Alert, message } = event {
            assert_eq!(key_id, key);
            return message;
        }
    };
    bench.press(position);
    assert!(alert().await.contains("ne répond pas"));

    fs::remove_dir_all(bench.host.user_folder().join("com.test.fake.sdPlugin")).unwrap();
    bench.host.reload().await;
    assert!(bench.core.key(key).is_some(), "the key waits for its plugin");
    bench.press(position);
    assert!(alert().await.contains("pas installé"));
}
