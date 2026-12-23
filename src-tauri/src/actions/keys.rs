use std::time::Duration;

use enigo::{
    Direction::{Click, Press, Release},
    Enigo, Key, Keyboard,
};
use serde::Deserialize;

use super::ActionResult;

const MAX_TEXT: usize = 5000;
const MAX_HOLD: u64 = 10_000;

#[derive(Deserialize)]
#[serde(tag = "mode", rename_all = "camelCase")]
pub enum Settings {
    Shortcut {
        #[serde(default)]
        shortcut: Option<Shortcut>,
        /// Milliseconds before the key is released: some games miss a press that is too short.
        #[serde(default)]
        hold: u64,
    },
    Text {
        #[serde(default)]
        text: String,
        /// Press Enter at the end.
        #[serde(default)]
        enter: bool,
    },
}

/// Recorded from a browser keyboard event.
#[derive(Deserialize)]
#[serde(default)]
pub struct Shortcut {
    ctrl: bool,
    shift: bool,
    alt: bool,
    meta: bool,
    /// `KeyboardEvent.code`, for keys that do not type a character.
    code: String,
    /// `KeyboardEvent.key`, for the others: it follows the layout (AZERTY, QWERTY…).
    key: String,
}

impl Default for Shortcut {
    fn default() -> Self {
        Self { ctrl: false, shift: false, alt: false, meta: false, code: String::new(), key: String::new() }
    }
}

pub async fn run(settings: Settings) -> ActionResult {
    // Blocking calls, and `Enigo` must stay on one thread.
    tokio::task::spawn_blocking(move || {
        let mut enigo = Enigo::new(&enigo::Settings::default())
            .map_err(|error| format!("Simulation du clavier indisponible : {error}"))?;
        match settings {
            Settings::Shortcut { shortcut, hold } => {
                let shortcut = shortcut.ok_or("Enregistre un raccourci.")?;
                press(&mut enigo, &shortcut, Duration::from_millis(hold.min(MAX_HOLD)))?;
                Ok("Raccourci envoyé.".into())
            }
            Settings::Text { text, enter } => {
                if text.is_empty() && !enter {
                    return Err("Écris un texte.".into());
                }
                if text.chars().count() > MAX_TEXT {
                    return Err(format!("Texte trop long ({MAX_TEXT} caractères maximum)."));
                }
                type_text(&mut enigo, &text, enter)?;
                Ok("Texte saisi.".into())
            }
        }
    })
    .await
    .map_err(|error| error.to_string())?
}

fn press(enigo: &mut impl Keyboard, shortcut: &Shortcut, hold: Duration) -> Result<(), String> {
    let key = main_key(shortcut)?;
    let modifiers = [
        (shortcut.ctrl, Key::Control),
        (shortcut.alt, Key::Alt),
        (shortcut.shift, Key::Shift),
        (shortcut.meta, Key::Meta),
    ];
    let wanted = || modifiers.iter().filter(|(on, _)| *on).map(|(_, key)| *key);

    let mut result = wanted().try_for_each(|modifier| enigo.key(modifier, Press));
    if result.is_ok() {
        result = if hold.is_zero() {
            enigo.key(key, Click)
        } else {
            let pressed = enigo.key(key, Press);
            std::thread::sleep(hold);
            pressed.and(enigo.key(key, Release))
        };
    }
    // Always released, even after an error: a stuck Ctrl key would be a nightmare.
    for modifier in wanted().collect::<Vec<_>>().into_iter().rev() {
        let released = enigo.key(modifier, Release);
        result = result.and(released);
    }
    result.map_err(|error| format!("Raccourci impossible : {error}"))
}

fn type_text(enigo: &mut impl Keyboard, text: &str, enter: bool) -> Result<(), String> {
    let text = text.replace("\r\n", "\n");
    // Sent apart: `Enigo::text` types new lines and tabs twice on Windows.
    let mut result = text.split_inclusive(['\n', '\t']).try_for_each(|part| {
        let (line, end) = match part.strip_suffix('\n') {
            Some(line) => (line, Some(Key::Return)),
            None => part.strip_suffix('\t').map_or((part, None), |line| (line, Some(Key::Tab))),
        };
        enigo.text(line)?;
        end.map_or(Ok(()), |key| enigo.key(key, Click))
    });
    if enter && result.is_ok() {
        result = enigo.key(Key::Return, Click);
    }
    result.map_err(|error| format!("Saisie impossible : {error}"))
}

fn main_key(shortcut: &Shortcut) -> Result<Key, String> {
    if let Some(key) = named_key(&shortcut.code) {
        return Ok(key);
    }
    let mut characters = shortcut.key.chars();
    match (characters.next(), characters.next()) {
        (Some(character), None) => character_key(character),
        _ => Err("Touche non prise en charge.".into()),
    }
}

/// The physical key that types this character on the layout of the window in front.
/// `Key::Unicode` would fail on Windows for characters that need Shift, such as "1" on AZERTY.
#[cfg(windows)]
fn character_key(character: char) -> Result<Key, String> {
    use windows_sys::Win32::UI::{
        Input::KeyboardAndMouse::{GetKeyboardLayout, VkKeyScanExW},
        WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId},
    };

    let mut buffer = [0; 2];
    let &mut [unit] = character.encode_utf16(&mut buffer) else {
        return Err("Touche non prise en charge.".into());
    };
    // SAFETY: plain queries. A null window or thread id falls back to the current thread.
    let scan = unsafe {
        let thread = GetWindowThreadProcessId(GetForegroundWindow(), std::ptr::null_mut());
        VkKeyScanExW(unit, GetKeyboardLayout(thread))
    };
    if scan == -1 {
        return Err(format!("La touche « {character} » n’existe pas sur ce clavier."));
    }
    // The low byte is the key, the high byte the modifiers: those come from the shortcut.
    Ok(Key::Other(u32::from(scan as u16 & 0xff)))
}

#[cfg(not(windows))]
fn character_key(character: char) -> Result<Key, String> {
    Ok(Key::Unicode(character.to_lowercase().next().unwrap_or(character)))
}

fn named_key(code: &str) -> Option<Key> {
    Some(match code {
        "Enter" | "NumpadEnter" => Key::Return,
        "Escape" => Key::Escape,
        "Tab" => Key::Tab,
        "Space" => Key::Space,
        "Backspace" => Key::Backspace,
        "Delete" => Key::Delete,
        "Home" => Key::Home,
        "End" => Key::End,
        "PageUp" => Key::PageUp,
        "PageDown" => Key::PageDown,
        "ArrowUp" => Key::UpArrow,
        "ArrowDown" => Key::DownArrow,
        "ArrowLeft" => Key::LeftArrow,
        "ArrowRight" => Key::RightArrow,
        "F1" => Key::F1,
        "F2" => Key::F2,
        "F3" => Key::F3,
        "F4" => Key::F4,
        "F5" => Key::F5,
        "F6" => Key::F6,
        "F7" => Key::F7,
        "F8" => Key::F8,
        "F9" => Key::F9,
        "F10" => Key::F10,
        "F11" => Key::F11,
        "F12" => Key::F12,
        "F13" => Key::F13,
        "F14" => Key::F14,
        "F15" => Key::F15,
        "F16" => Key::F16,
        "F17" => Key::F17,
        "F18" => Key::F18,
        "F19" => Key::F19,
        "F20" => Key::F20,
        #[cfg(windows)]
        "Numpad0" => Key::Numpad0,
        #[cfg(windows)]
        "Numpad1" => Key::Numpad1,
        #[cfg(windows)]
        "Numpad2" => Key::Numpad2,
        #[cfg(windows)]
        "Numpad3" => Key::Numpad3,
        #[cfg(windows)]
        "Numpad4" => Key::Numpad4,
        #[cfg(windows)]
        "Numpad5" => Key::Numpad5,
        #[cfg(windows)]
        "Numpad6" => Key::Numpad6,
        #[cfg(windows)]
        "Numpad7" => Key::Numpad7,
        #[cfg(windows)]
        "Numpad8" => Key::Numpad8,
        #[cfg(windows)]
        "Numpad9" => Key::Numpad9,
        "MediaPlayPause" => Key::MediaPlayPause,
        "MediaTrackNext" => Key::MediaNextTrack,
        "MediaTrackPrevious" => Key::MediaPrevTrack,
        "AudioVolumeUp" => Key::VolumeUp,
        "AudioVolumeDown" => Key::VolumeDown,
        "AudioVolumeMute" => Key::VolumeMute,
        #[cfg(any(windows, all(unix, not(target_os = "macos"))))]
        "Insert" => Key::Insert,
        #[cfg(any(windows, all(unix, not(target_os = "macos"))))]
        "PrintScreen" => Key::PrintScr,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use enigo::{Direction, InputError, InputResult};

    use super::*;

    /// Records what would be typed: tests must not touch the real keyboard.
    #[derive(Default)]
    struct Recorder {
        log: Vec<String>,
        fail_on_click: bool,
    }

    impl Keyboard for Recorder {
        fn fast_text(&mut self, _text: &str) -> InputResult<Option<()>> {
            Ok(None)
        }
        fn text(&mut self, text: &str) -> InputResult<()> {
            self.log.push(format!("text {text}"));
            Ok(())
        }
        fn key(&mut self, key: Key, direction: Direction) -> InputResult<()> {
            if self.fail_on_click && direction == Click {
                return Err(InputError::Simulate("test"));
            }
            self.log.push(format!("{key:?} {direction:?}"));
            Ok(())
        }
        fn raw(&mut self, _keycode: u16, _direction: Direction) -> InputResult<()> {
            unreachable!()
        }
    }

    fn ctrl_shift(key: &str, code: &str) -> Shortcut {
        Shortcut { ctrl: true, shift: true, key: key.into(), code: code.into(), ..Shortcut::default() }
    }

    #[test]
    fn presses_and_releases_in_order() {
        let mut recorder = Recorder::default();
        press(&mut recorder, &ctrl_shift("M", "Semicolon"), Duration::ZERO).unwrap();
        let key = format!("{:?} Click", character_key('m').unwrap());
        assert_eq!(recorder.log, ["Control Press", "Shift Press", &key, "Shift Release", "Control Release"]);
    }

    #[test]
    #[cfg(windows)]
    fn finds_the_same_key_with_or_without_shift() {
        assert_eq!(character_key('m'), character_key('M'));
        assert_eq!(character_key('m'), Ok(Key::Other(0x4d)));
        assert!(character_key('1').is_ok() && character_key('漢').is_err());
    }

    #[test]
    fn releases_modifiers_after_an_error() {
        let mut recorder = Recorder { fail_on_click: true, ..Recorder::default() };
        assert!(press(&mut recorder, &ctrl_shift("ArrowUp", "ArrowUp"), Duration::ZERO).is_err());
        assert_eq!(recorder.log[2..], ["Shift Release", "Control Release"]);
    }

    #[test]
    fn refuses_dead_keys_before_pressing_anything() {
        let mut recorder = Recorder::default();
        assert!(press(&mut recorder, &ctrl_shift("Dead", "BracketLeft"), Duration::ZERO).is_err());
        assert!(recorder.log.is_empty());
    }

    #[test]
    fn types_lines_and_tabs_once() {
        let mut recorder = Recorder::default();
        type_text(&mut recorder, "é\r\na\tb", true).unwrap();
        assert_eq!(recorder.log, ["text é", "Return Click", "text a", "Tab Click", "text b", "Return Click"]);
    }
}
