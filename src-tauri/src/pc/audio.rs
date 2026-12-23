//! Volumes and devices, through the Core Audio functions of Windows.

use std::ffi::c_void;

use anyhow::{Context, Result, bail};
use windows::{
    Win32::{
        Devices::FunctionDiscovery::PKEY_Device_FriendlyName,
        Media::Audio::{
            AudioSessionStateExpired, DEVICE_STATE_ACTIVE, EDataFlow, ERole, Endpoints::IAudioEndpointVolume, IAudioSessionControl2,
            IAudioSessionManager2, IMMDevice, IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator, eCapture, eCommunications,
            eConsole, eMultimedia, eRender,
        },
        System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree, STGM_READ},
    },
    core::{GUID, HRESULT, HSTRING, IUnknown, Interface, PCWSTR, PWSTR},
};

use super::{Choice, Level, LevelChange, Levels, Side, Target};
use crate::windows_list;

fn enumerator() -> Result<IMMDeviceEnumerator> {
    windows_list::use_com();
    // SAFETY: COM is ready on every thread after `use_com`.
    Ok(unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }?)
}

fn flow(side: Side) -> EDataFlow {
    match side {
        Side::Output => eRender,
        Side::Input => eCapture,
    }
}

pub fn levels() -> Result<Levels> {
    let enumerator = enumerator()?;
    let mut levels = Levels { front: windows_list::front_program().map(|name| name.to_lowercase()), ..Levels::default() };
    for side in [Side::Output, Side::Input] {
        // SAFETY: plain calls on objects this function owns.
        let Ok(device) = (unsafe { enumerator.GetDefaultAudioEndpoint(flow(side), eMultimedia) }) else { continue };
        let (level, device) = (endpoint(&device).and_then(|volume| read_endpoint(&volume)).ok(), describe(&device)?);
        match side {
            Side::Output => (levels.master, levels.output) = (level, device),
            Side::Input => (levels.microphone, levels.input) = (level, device),
        }
    }
    for (_, app, volume) in sessions(&enumerator)? {
        // SAFETY: as above.
        let level = unsafe { Level { volume: volume.GetMasterVolume()?, is_muted: volume.GetMute()?.as_bool() } };
        // A program may have several sessions: the first one speaks for all.
        levels.apps.entry(app.to_lowercase()).or_insert(level);
    }
    Ok(levels)
}

pub fn set_level(target: &Target, change: LevelChange) -> Result<()> {
    let enumerator = enumerator()?;
    let app = match target {
        Target::Master | Target::Microphone => {
            let flow = if *target == Target::Master { eRender } else { eCapture };
            // SAFETY: plain calls on objects this function owns. A null context is allowed.
            unsafe {
                let volume = endpoint(&enumerator.GetDefaultAudioEndpoint(flow, eMultimedia)?)?;
                match change {
                    LevelChange::Volume(value) => volume.SetMasterVolumeLevelScalar(value.clamp(0.0, 1.0), std::ptr::null())?,
                    LevelChange::Mute(is_muted) => volume.SetMute(is_muted, std::ptr::null())?,
                }
            }
            return Ok(());
        }
        Target::Front => windows_list::front_program().context("Aucune application au premier plan.")?,
        Target::App { app } => app.clone(),
        Target::Person { .. } => bail!("Discord règle lui-même ce volume."),
    };
    let mut is_found = false;
    for (_, name, volume) in sessions(&enumerator)? {
        if name.eq_ignore_ascii_case(&app) {
            is_found = true;
            // SAFETY: as above.
            unsafe {
                match change {
                    LevelChange::Volume(value) => volume.SetMasterVolume(value.clamp(0.0, 1.0), std::ptr::null())?,
                    LevelChange::Mute(is_muted) => volume.SetMute(is_muted, std::ptr::null())?,
                }
            }
        }
    }
    if !is_found {
        bail!("{app} ne joue pas de son en ce moment.");
    }
    Ok(())
}

fn endpoint(device: &IMMDevice) -> Result<IAudioEndpointVolume> {
    // SAFETY: the interface asked for is the one received.
    Ok(unsafe { device.Activate(CLSCTX_ALL, None) }?)
}

fn read_endpoint(volume: &IAudioEndpointVolume) -> Result<Level> {
    // SAFETY: plain calls on a live object.
    Ok(unsafe { Level { volume: volume.GetMasterVolumeLevelScalar()?, is_muted: volume.GetMute()?.as_bool() } })
}

/// Process and file name of each program that has a volume in the mixer of Windows, on every output.
fn sessions(enumerator: &IMMDeviceEnumerator) -> Result<Vec<(u32, String, ISimpleAudioVolume)>> {
    let mut found = Vec::new();
    // SAFETY: plain calls on objects this function owns.
    unsafe {
        let devices = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        for index in 0..devices.GetCount()? {
            // A device can disappear at any time: the others still count.
            let Ok(list) = devices
                .Item(index)
                .and_then(|device| device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None))
                .and_then(|manager| manager.GetSessionEnumerator())
            else {
                continue;
            };
            for index in 0..list.GetCount().unwrap_or(0) {
                let Ok(session) = list.GetSession(index).and_then(|session| session.cast::<IAudioSessionControl2>()) else { continue };
                if session.GetState().is_ok_and(|state| state == AudioSessionStateExpired) {
                    continue;
                }
                // Zero for the sounds of Windows itself.
                let process = session.GetProcessId().unwrap_or(0);
                if let (Some(name), Ok(volume)) = (windows_list::program_name(process), session.cast()) {
                    found.push((process, name, volume));
                }
            }
        }
    }
    Ok(found)
}

pub fn sound_apps() -> Result<Vec<Choice>> {
    let mut apps: Vec<Choice> = Vec::new();
    for (process, id, _) in sessions(&enumerator()?)? {
        if !apps.iter().any(|app| app.id.eq_ignore_ascii_case(&id)) {
            let name = windows_list::program_title(process).unwrap_or_else(|| id.trim_end_matches(".exe").to_owned());
            apps.push(Choice { id, name });
        }
    }
    apps.sort_by_key(|app| app.name.to_lowercase());
    Ok(apps)
}

pub fn devices(side: Side) -> Result<Vec<Choice>> {
    let enumerator = enumerator()?;
    // SAFETY: plain calls on objects this function owns.
    unsafe {
        let devices = enumerator.EnumAudioEndpoints(flow(side), DEVICE_STATE_ACTIVE)?;
        (0..devices.GetCount()?).map(|index| describe(&devices.Item(index)?)).collect()
    }
}

fn describe(device: &IMMDevice) -> Result<Choice> {
    // SAFETY: plain calls on an object that lives during the call.
    let name = unsafe { device.OpenPropertyStore(STGM_READ)?.GetValue(&PKEY_Device_FriendlyName)? }.to_string();
    Ok(Choice { id: device_id(device)?, name })
}

fn device_id(device: &IMMDevice) -> Result<String> {
    // SAFETY: the text is copied before it is freed, and Windows asks the caller to free it.
    unsafe {
        let text: PWSTR = device.GetId()?;
        let id = text.to_string();
        CoTaskMemFree(Some(text.0 as *const c_void));
        Ok(id?)
    }
}

/// Makes a device the default one, like the sound settings do.
///
/// Windows has no documented function for this. Every tool that switches outputs relies on this
/// interface, unchanged since Windows 7.
pub fn use_device(id: &str) -> Result<()> {
    const CLASS: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
    const INTERFACE: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);
    /// `SetDefaultEndpoint`: three functions of IUnknown, then ten others before it.
    const SLOT: usize = 13;
    type SetDefault = unsafe extern "system" fn(*mut c_void, PCWSTR, ERole) -> HRESULT;

    let known = [Side::Output, Side::Input].into_iter().any(|side| devices(side).is_ok_and(|list| list.iter().any(|device| device.id == id)));
    if !known {
        bail!("Ce périphérique audio n’est pas branché.");
    }
    let id = HSTRING::from(id);
    // SAFETY: `query` succeeded, so the object really has this interface and its table of functions.
    // The table belongs to the object, which lives until the end of the block.
    unsafe {
        let unknown: IUnknown = CoCreateInstance(&CLASS, None, CLSCTX_ALL)?;
        let mut raw = std::ptr::null_mut();
        unknown.query(&INTERFACE, &mut raw).ok()?;
        let policy = IUnknown::from_raw(raw);
        let table = *policy.as_raw().cast::<*const *const c_void>();
        let set_default: SetDefault = std::mem::transmute(*table.add(SLOT));
        for role in [eConsole, eMultimedia, eCommunications] {
            set_default(policy.as_raw(), PCWSTR(id.as_ptr()), role).ok()?;
        }
    }
    Ok(())
}

/// Plays three soft notes. Made here: there is no file to lose, nor any licence to respect.
pub fn chime() {
    use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
    static SOUND: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    let sound = SOUND.get_or_init(notes);
    // SAFETY: a complete WAV file, that stays in memory until the end of the program.
    unsafe { PlaySoundW(sound.as_ptr().cast(), std::ptr::null_mut(), SND_MEMORY | SND_ASYNC | SND_NODEFAULT) };
}

/// A WAV file, 16 bits, one channel.
fn notes() -> Vec<u8> {
    const RATE: u32 = 44_100;
    const NOTES: [f32; 3] = [659.3, 830.6, 987.8];
    const APART: f32 = 0.17;
    let length = (RATE as f32 * 1.5) as u32;
    let sample = |index: u32| {
        let now = index as f32 / RATE as f32;
        let sum: f32 = NOTES
            .iter()
            .enumerate()
            .filter_map(|(rank, note)| {
                let age = now - rank as f32 * APART;
                // Struck like a bell: a quick start, then a slow end.
                (age >= 0.0).then(|| (age * 200.0).min(1.0) * (-age * 4.5).exp() * (age * note * std::f32::consts::TAU).sin())
            })
            .sum();
        (sum * 0.22 * f32::from(i16::MAX)) as i16
    };
    let bytes = length * 2;
    let mut file = Vec::with_capacity(44 + bytes as usize);
    file.extend(b"RIFF");
    file.extend((36 + bytes).to_le_bytes());
    file.extend(b"WAVEfmt ");
    file.extend(16_u32.to_le_bytes());
    file.extend([1_u16, 1].map(u16::to_le_bytes).concat());
    file.extend([RATE, RATE * 2].map(u32::to_le_bytes).concat());
    file.extend([2_u16, 16].map(u16::to_le_bytes).concat());
    file.extend(b"data");
    file.extend(bytes.to_le_bytes());
    file.extend((0..length).flat_map(|index| sample(index).to_le_bytes()));
    file
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only reads: these tests run on the PC of the user.
    #[test]
    fn describes_the_sound_of_this_pc() {
        let levels = levels().unwrap();
        let outputs = devices(Side::Output).unwrap();
        assert!(levels.output.id.is_empty() || outputs.contains(&levels.output));
        assert!(levels.master.is_none_or(|level| (0.0..=1.0).contains(&level.volume)));
        assert!(sound_apps().unwrap().iter().all(|app| !app.name.is_empty() && levels.apps.contains_key(&app.id.to_lowercase())));
        assert!(use_device("nothing").is_err());
        assert!(set_level(&Target::App { app: "nothing.exe".into() }, LevelChange::Volume(0.5)).is_err());
    }

    #[test]
    fn the_default_device_can_be_set() {
        // The one already in use: nothing changes for the user.
        let output = levels().unwrap().output;
        if !output.id.is_empty() {
            use_device(&output.id).unwrap();
            assert_eq!(levels().unwrap().output, output);
        }
    }
}
