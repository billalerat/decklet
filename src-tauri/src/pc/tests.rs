use std::time::Instant;

use serde_json::json;

use super::*;
use crate::{
    actions::builtin::*,
    model::{Command, DeckInput, KeyButton, KeyPatch, Light, Position, Widget},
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
    Bench { core, page, _folder: folder }
}

impl Bench {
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
