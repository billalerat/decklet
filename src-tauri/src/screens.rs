//! The screens of this PC, and which one answers to fingers.

use serde::Serialize;

use crate::model::ScreenChoice;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Screen {
    /// Path of the monitor for Windows: the same after a restart, on the same socket.
    pub id: String,
    pub name: String,
    /// In physical pixels, on the virtual desktop.
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub is_primary: bool,
    pub is_touch: bool,
}

/// Finds a chosen screen again. Plugged into another socket, it has another path but the same model.
pub fn find<'a>(screens: &'a [Screen], choice: &ScreenChoice) -> Option<&'a Screen> {
    screens
        .iter()
        .find(|screen| screen.id == choice.id)
        .or_else(|| screens.iter().find(|screen| model(&screen.id).is_some() && model(&screen.id) == model(&choice.id)))
}

/// "JRP7006" in `\\?\DISPLAY#JRP7006#5&2f9f4b5&2&UID4352#{e6f07b5f-...}`.
fn model(id: &str) -> Option<&str> {
    id.split('#').nth(1).filter(|model| !model.is_empty())
}

#[cfg(not(windows))]
pub fn all() -> Vec<Screen> {
    Vec::new()
}

#[cfg(windows)]
pub use platform::all;

#[cfg(windows)]
mod platform {
    use windows_sys::{
        Win32::{
            Devices::Display::{
                DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
                DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_PATH_INFO, DISPLAYCONFIG_SOURCE_DEVICE_NAME,
                DISPLAYCONFIG_TARGET_DEVICE_NAME, DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes,
                QDC_ONLY_ACTIVE_PATHS, QueryDisplayConfig,
            },
            Foundation::{LPARAM, RECT},
            Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO, MONITORINFOEXW},
            UI::{
                Controls::{POINTER_DEVICE_INFO, POINTER_DEVICE_TYPE_TOUCH},
                Input::Pointer::GetPointerDevices,
                WindowsAndMessaging::MONITORINFOF_PRIMARY,
            },
        },
        core::BOOL,
    };

    use super::Screen;

    pub fn all() -> Vec<Screen> {
        let names = monitor_names();
        let touch = touch_monitors();
        monitors()
            .into_iter()
            .filter_map(|monitor| {
                let mut info = MONITORINFOEXW::default();
                info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
                // SAFETY: the structure says its own size, which includes the name.
                if unsafe { GetMonitorInfoW(monitor, (&raw mut info).cast::<MONITORINFO>()) } == 0 {
                    return None;
                }
                let device = text(&info.szDevice);
                let RECT { left, top, right, bottom } = info.monitorInfo.rcMonitor;
                let (id, name) = names
                    .iter()
                    .find(|(source, ..)| *source == device)
                    .map_or_else(|| (device.clone(), String::new()), |(_, id, name)| (id.clone(), name.clone()));
                Some(Screen {
                    name: if name.is_empty() { device.trim_start_matches(r"\\.\").to_owned() } else { name },
                    id,
                    x: left,
                    y: top,
                    width: right - left,
                    height: bottom - top,
                    is_primary: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
                    is_touch: touch.contains(&monitor),
                })
            })
            .collect()
    }

    fn monitors() -> Vec<HMONITOR> {
        unsafe extern "system" fn collect(monitor: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> BOOL {
            // SAFETY: `list` is the vector below, used by nobody else during the enumeration.
            unsafe { (*(list as *mut Vec<HMONITOR>)).push(monitor) };
            1
        }
        let mut list = Vec::new();
        // SAFETY: the callback only runs during this call.
        unsafe { EnumDisplayMonitors(std::ptr::null_mut(), std::ptr::null(), Some(collect), (&raw mut list) as LPARAM) };
        list
    }

    fn touch_monitors() -> Vec<HMONITOR> {
        let mut count = 0;
        // SAFETY: the first call asks for the size, the second fills a buffer of that size.
        let devices = unsafe {
            GetPointerDevices(&mut count, std::ptr::null_mut());
            let mut devices = vec![POINTER_DEVICE_INFO::default(); count as usize];
            if count == 0 || GetPointerDevices(&mut count, devices.as_mut_ptr()) == 0 {
                return Vec::new();
            }
            devices.truncate(count as usize);
            devices
        };
        devices
            .into_iter()
            .filter(|device| device.pointerDeviceType == POINTER_DEVICE_TYPE_TOUCH && !device.monitor.is_null())
            .map(|device| device.monitor)
            .collect()
    }

    /// For each active output: its GDI name ("\\.\DISPLAY3"), the path of the monitor, and its own name.
    fn monitor_names() -> Vec<(String, String, String)> {
        // SAFETY: every buffer is as long as Windows was told, and every header says its size.
        unsafe {
            let (mut path_count, mut mode_count) = (0, 0);
            if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut path_count, &mut mode_count) != 0 {
                return Vec::new();
            }
            let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); path_count as usize];
            let mut modes = vec![std::mem::zeroed(); mode_count as usize];
            let status = QueryDisplayConfig(
                QDC_ONLY_ACTIVE_PATHS,
                &mut path_count,
                paths.as_mut_ptr(),
                &mut mode_count,
                modes.as_mut_ptr(),
                std::ptr::null_mut(),
            );
            if status != 0 {
                return Vec::new();
            }
            paths.truncate(path_count as usize);
            paths
                .iter()
                .filter_map(|path| {
                    let mut source: DISPLAYCONFIG_SOURCE_DEVICE_NAME = std::mem::zeroed();
                    source.header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
                        r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                        size: size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
                        adapterId: path.sourceInfo.adapterId,
                        id: path.sourceInfo.id,
                    };
                    let mut target: DISPLAYCONFIG_TARGET_DEVICE_NAME = std::mem::zeroed();
                    target.header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
                        r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
                        size: size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32,
                        adapterId: path.targetInfo.adapterId,
                        id: path.targetInfo.id,
                    };
                    let is_known = DisplayConfigGetDeviceInfo(&mut source.header) == 0
                        && DisplayConfigGetDeviceInfo(&mut target.header) == 0;
                    is_known.then(|| {
                        let name = text(&target.monitorFriendlyDeviceName);
                        (text(&source.viewGdiDeviceName), text(&target.monitorDevicePath), name)
                    })
                })
                .collect()
        }
    }

    fn text(buffer: &[u16]) -> String {
        let end = buffer.iter().position(|unit| *unit == 0).unwrap_or(buffer.len());
        String::from_utf16_lossy(&buffer[..end])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(id: &str) -> Screen {
        let (x, y, width, height) = (0, 0, 1024, 600);
        Screen { id: id.into(), name: "Petit".into(), x, y, width, height, is_primary: false, is_touch: true }
    }

    #[test]
    fn finds_the_chosen_screen_again() {
        let screens = [screen(r"\\?\DISPLAY#AUSAA1D#5&2&UID1#{a}"), screen(r"\\?\DISPLAY#JRP7006#5&2&UID2#{a}")];
        let choice = |id: &str| ScreenChoice { id: id.into(), name: "Petit".into() };
        assert_eq!(find(&screens, &choice(&screens[1].id)), Some(&screens[1]));
        assert_eq!(find(&screens, &choice(r"\\?\DISPLAY#JRP7006#5&9&UID7#{a}")), Some(&screens[1]), "other socket");
        assert_eq!(find(&screens, &choice(r"\\?\DISPLAY#LEN65F5#5&2&UID3#{a}")), None);
        assert_eq!(find(&screens, &choice("DISPLAY1")), None);
    }

    #[cfg(windows)]
    #[test]
    fn describes_this_pc() {
        let screens = all();
        assert_eq!(screens.iter().filter(|screen| screen.is_primary).count(), 1);
        assert!(screens.iter().all(|screen| screen.width > 0 && screen.height > 0 && !screen.name.is_empty()));
    }
}
