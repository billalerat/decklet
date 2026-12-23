use std::time::Instant;

use serde_json::json;

use super::*;
use crate::{
    actions::builtin::*,
    model::{Command, DeckInput, Gesture, KeyAction, KeyButton, KeyPatch, Light, Position, TimerPhase, Widget},
};

struct Bench {
    core: Arc<Core>,
    page: uuid::Uuid,
    _folder: tempfile::TempDir,
}

/// The PC is always the fake one in tests.
async fn bench(keys: &[(&str, serde_json::Value)]) -> Bench {
    let folder = tempfile::tempdir().unwrap();
    let core = Core::open(folder.path().into()).unwrap();
    let page = core.state().active_page_id;
    for (column, (action, settings)) in (0..).zip(keys) {
        let position = Position { column, row: 0 };
        core.dispatch(Command::KeyAssign { page_id: page, position, action_id: (*action).into() }).unwrap();
        core.dispatch(Command::KeyResize { page_id: page, position, columns: 1, rows: 1 }).unwrap();
        let patch = KeyPatch { settings: settings.as_object().cloned(), ..KeyPatch::default() };
        core.dispatch(Command::KeyUpdate { page_id: page, position, patch }).unwrap();
    }
    start(&core);
    crate::timers::start(&core);
    Bench { core, page, _folder: folder }
}

impl Bench {
    fn position(column: u8) -> Position {
        Position { column, row: 0 }
    }

    fn set_gesture(&self, column: u8, gesture: Gesture, action: &str, settings: serde_json::Value) {
        let action = KeyAction { action_id: action.into(), settings: settings.as_object().unwrap().clone() };
        let position = Self::position(column);
        self.core.dispatch(Command::KeySetGesture { page_id: self.page, position, gesture, action: Some(action) }).unwrap();
    }

    /// A finger on a key, for this many milliseconds.
    async fn touch(&self, column: u8, millis: u64) {
        let (page_id, position) = (self.page, Self::position(column));
        self.core.handle_input(DeckInput::KeyDown { page_id, position });
        tokio::time::sleep(Duration::from_millis(millis)).await;
        self.core.handle_input(DeckInput::KeyUp { page_id, position });
    }

    async fn master(&self) -> u32 {
        (self.core.pc().read_level(&Target::Master).await.unwrap().volume * 100.0).round() as u32
    }

    fn display(&self, column: u8) -> Option<crate::model::Display> {
        let key = self.core.state().profile.pages[0].keys[&Position { column, row: 0 }].id;
        self.core.presentation().displays.into_iter().find(|display| display.key_id == key)
    }

    async fn until(&self, column: u8, what: &str, check: impl Fn(&crate::model::Display) -> bool) {
        let end = Instant::now() + Duration::from_secs(3);
        while !self.display(column).as_ref().is_some_and(&check) {
            assert!(Instant::now() < end, "{what}: {:?}", self.display(column));
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    async fn press(&self, column: u8) -> String {
        self.core.run_key(self.page, Position { column, row: 0 }).await.unwrap()
    }

    async fn refused(&self, column: u8) -> String {
        self.core.run_key(self.page, Position { column, row: 0 }).await.unwrap_err()
    }
}

fn channel(display: &crate::model::Display, index: usize) -> (f32, bool, bool) {
    match &display.widget {
        Some(Widget::Mixer { channels }) => (channels[index].volume, channels[index].is_muted, channels[index].is_available),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn sliders_follow_the_finger_and_the_pc() {
    let channels = json!({ "channels": [{ "target": "master" }, { "target": "app", "app": "Discord.exe" }, { "target": "front" }, { "target": "app", "app": "absent.exe" }] });
    let bench = bench(&[(MIXER, channels)]).await;
    bench.until(0, "first levels", |display| channel(display, 0) == (0.72, false, true)).await;
    assert_eq!(channel(&bench.display(0).unwrap(), 2), (0.8, false, true), "the game in front");
    assert_eq!(channel(&bench.display(0).unwrap(), 3), (0.0, false, false), "closed program");

    let position = Position { column: 0, row: 0 };
    for value in [0.3, 0.2, 0.1] {
        bench.core.handle_input(DeckInput::Slide { page_id: bench.page, position, index: 1, value });
    }
    bench.until(0, "last position", |display| channel(display, 1) == (0.1, false, true)).await;
    let button = KeyButton::Mute { index: 0 };
    bench.core.handle_input(DeckInput::Button { page_id: bench.page, position, button });
    bench.until(0, "muted", |display| channel(display, 0) == (0.72, true, true)).await;
}

#[tokio::test]
async fn volume_keys_change_by_steps() {
    let bench = bench(&[
        (VOLUME, json!({ "target": "master", "change": "up", "amount": 20 })),
        (VOLUME, json!({ "target": "microphone", "change": "mute" })),
        (AUDIO_DEVICE, json!({ "deviceId": "speakers", "deviceName": "Haut-parleurs (Petit ampli)", "otherId": "headset", "otherName": "Casque (Sans fil)" })),
    ])
    .await;
    assert_eq!(bench.press(0).await, "PC : 92 %.");
    assert_eq!(bench.press(0).await, "PC : 100 %.");
    bench.until(0, "status", |display| display.status == "100 %").await;
    bench.press(1).await;
    bench.until(1, "red", |display| display.light == Light::Alert && display.symbol == Some("mic-off")).await;

    bench.until(2, "first device", |display| display.title == "Petit ampli" && display.status == "Utilisé").await;
    bench.press(2).await;
    bench.until(2, "second device", |display| display.title == "Sans fil" && display.symbol == Some("headphones")).await;
    bench.press(2).await;
    bench.until(2, "back", |display| display.title == "Petit ampli").await;
}

#[tokio::test]
async fn follows_a_device_that_changes_its_id() {
    // Its mode changed since the keys were made: another id, another number.
    let old = |name| json!({ "deviceId": "gone", "deviceName": name });
    let bench = bench(&[
        (AUDIO_DEVICE, json!({ "deviceId": "gone", "deviceName": "Haut-parleurs (2- Petit ampli)", "otherId": "headset", "otherName": "Casque (Sans fil)" })),
        (AUDIO_DEVICE, old("Haut-parleurs (Petit ampli)")),
        (AUDIO_DEVICE, old("Haut-parleurs (Autre)")),
        (AUDIO_DEVICE, json!({ "deviceId": "speakers", "deviceName": "Haut-parleurs (4- Petit ampli)", "otherId": "gone", "otherName": "Casque (Autre)" })),
        (AUDIO_DEVICE, json!({ "deviceId": "gone", "deviceName": "Haut-parleurs (2- Petit ampli)", "otherId": "speakers", "otherName": "Haut-parleurs (4- Petit ampli)" })),
    ])
    .await;
    bench.until(0, "same device", |display| display.title == "Petit ampli" && display.status == "Utilisé").await;
    assert_eq!(bench.press(0).await, "Sans fil est utilisé.");
    bench.until(0, "other device", |display| display.title == "Sans fil").await;
    assert_eq!(bench.press(0).await, "Petit ampli est utilisé.");
    assert_eq!(bench.press(1).await, "Petit ampli est utilisé.");
    assert_eq!(bench.refused(2).await, "Autre n’est pas branché.");
    assert_eq!(bench.refused(3).await, "Autre n’est pas branché.");
    assert_eq!(bench.press(4).await, "Petit ampli est utilisé.", "both names are the same device");
}

#[tokio::test]
async fn music_and_sensors_are_live() {
    let bench = bench(&[(PLAYER, json!({})), (MEDIA, json!({ "command": "next" })), (MONITOR, json!({})), (MONITOR, json!({ "sensor": "gpuTemperature" }))]).await;
    let playing = |display: &crate::model::Display| match &display.widget {
        Some(Widget::Player { title, is_playing, cover, .. }) => (title.clone(), *is_playing, cover.clone()),
        other => panic!("{other:?}"),
    };
    bench.until(0, "title and cover", |display| playing(display).0 == "Premier titre" && playing(display).2.is_some()).await;
    let first = playing(&bench.display(0).unwrap()).2;
    bench.press(1).await;
    bench.until(0, "next title, with its own cover", |display| playing(display).0.starts_with("Un deuxième") && playing(display).2 != first).await;
    bench.press(0).await;
    bench.until(0, "paused", |display| !playing(display).1).await;

    let gauges = |display: &crate::model::Display| match &display.widget {
        Some(Widget::Monitor { gauges, history }) => (gauges.iter().map(|gauge| gauge.text.clone()).collect::<Vec<_>>(), history.len()),
        other => panic!("{other:?}"),
    };
    bench.until(2, "sensors", |display| gauges(display).0 == ["34 %", "88 %", "57 %", "64°"]).await;
    bench.until(3, "history", |display| gauges(display).0 == ["64°"] && gauges(display).1 >= 2).await;
}

#[tokio::test]
async fn shows_any_sensor_and_the_whole_board() {
    let sensor = |id: &str| (MONITOR, json!({ "sensor": id, "name": "Ancien nom" }));
    let bench = bench(&[
        sensor("hwinfo/Carte mère/Ventilateur 1"),
        sensor("net.down"),
        sensor("hwinfo/Parti/Capteur"),
        sensor("cpu.temp"),
        sensor("dashboard"),
    ])
    .await;
    let one = |display: &crate::model::Display| match &display.widget {
        Some(Widget::Monitor { gauges, history }) if gauges.len() == 1 => (gauges[0].name.clone(), gauges[0].text.clone(), history.len()),
        other => panic!("{other:?}"),
    };
    bench.until(0, "a fan of HWiNFO, without a flat graph", |display| one(display) == ("Ventilateur 1".into(), "980 tr/min".into(), 0)).await;
    bench.until(1, "a graph", |display| one(display).0 == "Réception" && one(display).2 >= 2).await;
    bench.until(2, "nothing said", |display| one(display) == ("Ancien nom".into(), "–".into(), 0)).await;
    bench.until(3, "the processor", |display| one(display).1 == "57°").await;
    bench.until(4, "bars: too small for the board", |display| matches!(&display.widget, Some(Widget::Monitor { gauges, .. }) if gauges.len() == 4)).await;

    let position = Position { column: 0, row: 1 };
    bench.core.dispatch(Command::KeyAssign { page_id: bench.page, position, action_id: MONITOR.into() }).unwrap();
    bench.core.dispatch(Command::KeyResize { page_id: bench.page, position, columns: 5, rows: 2 }).unwrap();
    let patch = KeyPatch { settings: json!({ "sensor": "dashboard" }).as_object().cloned(), ..KeyPatch::default() };
    bench.core.dispatch(Command::KeyUpdate { page_id: bench.page, position, patch }).unwrap();
    let end = Instant::now() + Duration::from_secs(3);
    let board = loop {
        let displays = bench.core.presentation().displays;
        if let Some(board) = displays.into_iter().find_map(|display| if let Some(Widget::Board(board)) = display.widget { Some(board) } else { None }) {
            break board;
        }
        assert!(Instant::now() < end);
        tokio::time::sleep(Duration::from_millis(10)).await;
    };
    assert_eq!((board.cpu.load, board.cpu.temperature, board.cpu.details), (Some(34.0), Some(57.0), vec!["92 W".into(), "5,3 GHz".into()]));
    assert_eq!((board.gpu.name.as_str(), board.gpu.details), ("RTX 5070 Ti", vec!["246 W".into(), "9,4 Go".into()]));
    let bars: Vec<_> = board.bars.iter().map(|bar| (bar.name.as_str(), bar.text.as_str())).collect();
    assert_eq!(bars, [("RAM", "18,2 Go / 31,8 Go"), ("Disque C:", "124 Go libres"), ("Disque D:", "1,1 To libres")]);
    assert_eq!(board.uptime, "8 h 50");
}

#[tokio::test]
async fn its_own_reading_of_the_processor_comes_first() {
    let bench = bench(&[(MONITOR, json!({ "sensor": "cpu.temp" }))]).await;
    let shows = |text: &'static str| move |display: &crate::model::Display| matches!(&display.widget, Some(Widget::Monitor { gauges, .. }) if gauges[0].text == text);
    bench.until(0, "HWiNFO", shows("57°")).await;
    bench.core.pc().set_processor_access(true).await.unwrap();
    assert_eq!(bench.core.pc().processor_access().await, Ok(Access::Ready));
    bench.until(0, "Decklet itself", shows("55°")).await;
    bench.core.pc().set_processor_access(false).await.unwrap();
    bench.until(0, "HWiNFO again", shows("57°")).await;
}

#[test]
fn shortens_the_names_of_devices() {
    for (name, short) in [
        ("Haut-parleurs (2- Fosi Audio C3)", "Fosi Audio C3"),
        ("XG27AQDMGR (NVIDIA High Definition Audio)", "XG27AQDMGR"),
        ("Haut-parleurs (Realtek(R) Audio)", "Realtek(R) Audio"),
        ("Casque", "Casque"),
    ] {
        assert_eq!(keys::short_device_name(name), short);
    }
}

#[tokio::test]
async fn one_key_three_gestures() {
    let set = |amount| json!({ "target": "master", "change": "set", "amount": amount });
    let bench = bench(&[(VOLUME, set(10))]).await;
    bench.set_gesture(0, Gesture::Double, VOLUME, set(20));
    bench.set_gesture(0, Gesture::Long, VOLUME, set(30));

    bench.touch(0, 30).await;
    assert_eq!(bench.master().await, 72, "a second press may still come");
    tokio::time::sleep(Duration::from_millis(330)).await;
    assert_eq!(bench.master().await, 10);

    bench.touch(0, 30).await;
    tokio::time::sleep(Duration::from_millis(80)).await;
    bench.touch(0, 30).await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(bench.master().await, 20, "only the double press");

    bench.touch(0, 600).await;
    tokio::time::sleep(Duration::from_millis(330)).await;
    assert_eq!(bench.master().await, 30, "only the long press");
    let refused = Command::KeySetGesture { page_id: bench.page, position: Bench::position(0), gesture: Gesture::Long, action: Some(KeyAction { action_id: FOLDER.into(), settings: Default::default() }) };
    assert!(bench.core.dispatch(refused).is_err());
}

#[tokio::test]
async fn several_actions_on_one_key() {
    let volume = |amount| json!({ "actionId": VOLUME, "settings": { "target": "master", "change": "up", "amount": amount }, "wait": 10 });
    let bench = bench(&[
        (MULTI, json!({ "steps": [volume(5), volume(10)] })),
        (MULTI, json!({ "mode": "alternate", "steps": [volume(1), volume(2)] })),
        (MULTI, json!({ "steps": [volume(1), { "actionId": OPEN_URL, "settings": { "url": "" } }, volume(1)] })),
        (MULTI, json!({ "steps": [] })),
    ])
    .await;
    assert_eq!(bench.press(0).await, "2 actions faites.");
    assert_eq!(bench.master().await, 87);
    for expected in [88, 90, 91] {
        bench.press(1).await;
        assert_eq!(bench.master().await, expected);
    }
    let error = bench.core.run_key(bench.page, Bench::position(2)).await.unwrap_err();
    assert!(error.starts_with("Action 2 :"), "{error}");
    assert_eq!(bench.master().await, 92, "stops at the first problem");
    assert!(bench.core.run_key(bench.page, Bench::position(3)).await.is_err());
}

#[tokio::test]
async fn timers_count_pause_and_ring() {
    let bench = bench(&[(TIMER, json!({ "seconds": 1 })), (TIMER, json!({ "kind": "stopwatch" }))]).await;
    let timer = |display: &crate::model::Display| match &display.widget {
        Some(Widget::Timer { text, phase, .. }) => (text.clone(), *phase),
        other => panic!("{other:?}"),
    };
    bench.until(0, "ready", |display| timer(display) == ("0:01".into(), TimerPhase::Idle)).await;
    bench.touch(0, 20).await;
    bench.touch(1, 20).await;
    bench.until(0, "running", |display| timer(display).1 == TimerPhase::Running).await;
    bench.touch(0, 20).await;
    bench.until(0, "paused", |display| timer(display).1 == TimerPhase::Paused).await;
    bench.touch(0, 20).await;
    bench.until(0, "ringing", |display| timer(display) == ("0:00".into(), TimerPhase::Ringing)).await;
    bench.touch(0, 20).await;
    bench.until(0, "ready again", |display| timer(display) == ("0:01".into(), TimerPhase::Idle)).await;
    bench.until(1, "counts up", |display| timer(display).0 == "0:01").await;
    bench.touch(1, 600).await;
    bench.until(1, "a long press resets", |display| timer(display) == ("0:00".into(), TimerPhase::Idle)).await;
}
