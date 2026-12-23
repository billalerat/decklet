//! The windows open on this PC, from front to back.

use std::{ffi::c_void, sync::Once};

use windows_sys::{
    Win32::{
        Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW},
        System::Com::CoIncrementMTAUsage,
        Foundation::{CloseHandle, HWND, LPARAM},
        Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
        System::Threading::{AttachThreadInput, GetCurrentThreadId, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW},
        UI::WindowsAndMessaging::{
            BringWindowToTop, EnumChildWindows, EnumWindows, GWL_EXSTYLE, GetClassNameW, GetForegroundWindow, GetSystemMetrics, GetWindowLongPtrW, GetWindowTextW,
            GetWindowThreadProcessId, IsIconic, IsWindowVisible, SM_CMONITORS, SW_RESTORE,
            SetForegroundWindow, ShowWindow, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
            WS_EX_TRANSPARENT,
        },
    },
    core::BOOL,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenWindow {
    pub handle: isize,
    pub process: u32,
    pub title: String,
}

/// Windows with a title, that the user can see or restore.
pub fn all() -> Vec<OpenWindow> {
    unsafe extern "system" fn collect(window: HWND, list: LPARAM) -> BOOL {
        // SAFETY: `list` is the vector below, used by nobody else during the enumeration.
        unsafe {
            if IsWindowVisible(window) != 0 {
                let mut title = [0; 256];
                let length = GetWindowTextW(window, title.as_mut_ptr(), title.len() as i32).max(0) as usize;
                let mut process = 0;
                GetWindowThreadProcessId(window, &mut process);
                if length > 0 {
                    let title = String::from_utf16_lossy(&title[..length]);
                    (*(list as *mut Vec<OpenWindow>)).push(OpenWindow { handle: window as isize, process, title });
                }
            }
        }
        1
    }
    let mut windows = Vec::new();
    // SAFETY: the callback only runs during this call.
    unsafe { EnumWindows(Some(collect), (&raw mut windows) as LPARAM) };
    windows
}

/// Where Chromium applications draw their page: the window itself, or one inside it.
pub fn page_handles(window: isize) -> Vec<isize> {
    unsafe extern "system" fn collect(window: HWND, list: LPARAM) -> BOOL {
        // SAFETY: `list` is the vector below, used by nobody else during the enumeration.
        unsafe {
            if class_name(window) == "Chrome_RenderWidgetHostHWND" {
                (*(list as *mut Vec<isize>)).push(window as isize);
            }
        }
        1
    }
    let mut handles = vec![window];
    // SAFETY: the callback only runs during this call.
    unsafe { EnumChildWindows(window as HWND, Some(collect), (&raw mut handles) as LPARAM) };
    handles
}

fn class_name(window: HWND) -> String {
    let mut class = [0; 64];
    // SAFETY: the length of the buffer is given to the function.
    let length = unsafe { GetClassNameW(window, class.as_mut_ptr(), class.len() as i32) }.max(0) as usize;
    String::from_utf16_lossy(&class[..length])
}

/// The application the user is in, or was in just before coming to Decklet.
pub fn last_application(is_excluded: impl Fn(u32) -> bool) -> Option<OpenWindow> {
    let own = std::process::id();
    // Front to back is also the order of last use.
    all().into_iter().find(|window| window.process != own && is_application(window.handle) && !is_excluded(window.process))
}

/// Leaves out the desktop, the taskbar, overlays, and apps that Windows keeps hidden.
fn is_application(handle: isize) -> bool {
    let window = handle as HWND;
    // SAFETY: plain queries, harmless if the window has just closed.
    unsafe {
        let style = GetWindowLongPtrW(window, GWL_EXSTYLE) as u32;
        let mut cloaked = 0_u32;
        DwmGetWindowAttribute(window, DWMWA_CLOAKED as u32, (&raw mut cloaked).cast(), size_of::<u32>() as u32);
        let class = class_name(window);
        IsIconic(window) == 0
            && cloaked == 0
            && style & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT) == 0
            && !matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
    }
}

/// Makes COM ready on every thread that did not start it itself.
pub fn use_com() {
    static STARTED: Once = Once::new();
    STARTED.call_once(|| {
        let mut cookie = std::ptr::null_mut();
        // SAFETY: a plain call. The cookie is dropped on purpose: COM stays ready until the end.
        unsafe { CoIncrementMTAUsage(&mut cookie) };
    });
}

/// File name of the program the user is in. Looking at Decklet does not count.
pub fn front_program() -> Option<String> {
    let mut process = 0;
    // SAFETY: a plain query, that writes the process here.
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut process) };
    if process == 0 || process == std::process::id() {
        process = last_application(|_| false)?.process;
    }
    program_name(process)
}

/// The program in front. None for Decklet.
pub fn front_process() -> Option<u32> {
    let mut process = 0;
    // SAFETY: a plain query, that writes the process here.
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut process) };
    (process != 0 && process != std::process::id()).then_some(process)
}

/// File name of the program in front, and of all those that have a window. None while Decklet is in front.
pub fn programs(with_open: bool) -> Option<(String, Vec<String>)> {
    let process = front_process()?;
    let mut open: Vec<u32> = if with_open { all().into_iter().map(|window| window.process).collect() } else { Vec::new() };
    open.sort_unstable();
    open.dedup();
    Some((program_name(process)?, open.into_iter().filter_map(program_name).collect()))
}

/// Applications with a window the user can see: file name, and the name they give themselves.
pub fn applications() -> Vec<(String, String)> {
    let own = std::process::id();
    let mut found: Vec<(String, String)> = Vec::new();
    for window in all().into_iter().filter(|window| window.process != own && is_application(window.handle)) {
        if let Some(app) = program_name(window.process)
            && !found.iter().any(|(other, _)| *other == app)
        {
            let name = program_title(window.process).unwrap_or(window.title);
            found.push((app, name));
        }
    }
    found.sort_by_key(|(_, name)| name.to_lowercase());
    found
}

/// Name a program gives itself, such as "Google Chrome" for "chrome.exe".
pub fn program_title(process: u32) -> Option<String> {
    let path: Vec<u16> = program_path(process)?.encode_utf16().chain([0]).collect();
    // SAFETY: the buffer has the size Windows asked for, and what it points to is read before it is freed.
    unsafe {
        let size = GetFileVersionInfoSizeW(path.as_ptr(), std::ptr::null_mut());
        let mut data = vec![0_u8; size as usize];
        if size == 0 || GetFileVersionInfoW(path.as_ptr(), 0, size, data.as_mut_ptr().cast()) == 0 {
            return None;
        }
        let find = |name: &str| {
            let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
            let (mut start, mut length) = (std::ptr::null_mut::<c_void>(), 0);
            let is_found = VerQueryValueW(data.as_ptr().cast(), name.as_ptr(), &mut start, &mut length) != 0;
            (is_found && length > 0).then_some((start.cast::<u16>(), length as usize))
        };
        // The texts are filed under a language and a character set.
        let (languages, _) = find(r"\VarFileInfo\Translation")?;
        let (language, charset) = (*languages, *languages.add(1));
        let (text, length) = find(&format!(r"\StringFileInfo\{language:04x}{charset:04x}\FileDescription"))?;
        let text = String::from_utf16_lossy(std::slice::from_raw_parts(text, length));
        let text = text.trim_matches(['\0', ' ']);
        (!text.is_empty()).then(|| text.to_owned())
    }
}

/// File name of a program, such as "Discord.exe".
pub fn program_name(process: u32) -> Option<String> {
    program_path(process)?.rsplit('\\').next().map(str::to_owned)
}

fn program_path(process: u32) -> Option<String> {
    // SAFETY: the handle is closed below, and the buffer length is given to the function.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process);
        if handle.is_null() {
            return None;
        }
        let mut path = [0; 1024];
        let mut length = path.len() as u32;
        let is_known = QueryFullProcessImageNameW(handle, 0, path.as_mut_ptr(), &mut length) != 0;
        CloseHandle(handle);
        is_known.then(|| String::from_utf16_lossy(&path[..length as usize]))
    }
}

/// The window in front, to come back to it later. Zero when there is none.
pub fn front() -> isize {
    // SAFETY: a plain query.
    unsafe { GetForegroundWindow() as isize }
}

/// Windows reserves this to the program in front. A click on the virtual deck does not count,
/// since the deck never takes the focus: joining the input of the front window for a moment does.
pub fn bring_to_front(handle: isize) {
    let window = handle as HWND;
    // SAFETY: these calls do nothing if a window has closed, and the attachment is always undone.
    unsafe {
        if IsIconic(window) != 0 {
            ShowWindow(window, SW_RESTORE);
        }
        let front = GetWindowThreadProcessId(GetForegroundWindow(), std::ptr::null_mut());
        let own = GetCurrentThreadId();
        let is_attached = front != 0 && front != own && AttachThreadInput(own, front, 1) != 0;
        BringWindowToTop(window);
        SetForegroundWindow(window);
        if is_attached {
            AttachThreadInput(own, front, 0);
        }
    }
}

pub fn screen_count() -> usize {
    // SAFETY: a plain query.
    unsafe { GetSystemMetrics(SM_CMONITORS) }.max(1) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn describes_this_pc() {
        assert!(screen_count() >= 1);
        assert!(program_name(std::process::id()).unwrap().starts_with("decklet"));
        let explorer = all().into_iter().find(|window| program_name(window.process).is_some_and(|name| name.eq_ignore_ascii_case("explorer.exe")));
        assert!(explorer.is_none_or(|window| program_title(window.process).is_some()));
        let first = last_application(|_| false);
        if let Some(first) = first {
            assert_ne!(last_application(|process| process == first.process).map(|next| next.process), Some(first.process));
        }
    }
}
