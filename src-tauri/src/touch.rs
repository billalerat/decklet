//! Fingers on the virtual deck.
//!
//! Left alone, Windows turns a touch into a mouse: the cursor jumps under the finger, and leaves the
//! game the user is playing. An invisible window over the page takes the touches first, so Windows
//! never does this, and hands them to the page as real touch events.

use std::{cell::RefCell, sync::Once};

use serde_json::json;
use webview2_com::{
    CallDevToolsProtocolMethodCompletedHandler,
    Microsoft::Web::WebView2::Win32::{ICoreWebView2, ICoreWebView2Controller},
};
use windows::core::{HSTRING, w};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::Gdi::ScreenToClient,
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Controls::{
            FEEDBACK_TOUCH_CONTACTVISUALIZATION, FEEDBACK_TOUCH_DOUBLETAP, FEEDBACK_TOUCH_PRESSANDHOLD,
            FEEDBACK_TOUCH_RIGHTTAP, FEEDBACK_TOUCH_TAP, SetWindowFeedbackSetting,
        },
        HiDpi::GetDpiForWindow,
        Input::KeyboardAndMouse::{ReleaseCapture, SetCapture},
        WindowsAndMessaging::*,
    },
};

/// Marks the deck window. TouchIsole, a tool that does the same for a whole screen, leaves it alone.
const DECK_PROPERTY: windows::core::PCWSTR = w!("DeckletDeck");
const CLASS: windows::core::PCWSTR = w!("DeckletTouch");
/// Windows numbers the fingers with 16 bits.
const MOUSE: u32 = 0x1_0000;

struct Surface {
    page: ICoreWebView2,
    /// The fingers on the screen, in the pixels of the page.
    contacts: Contacts,
}

#[derive(Default)]
struct Contacts(Vec<(u32, f64, f64)>);

impl Contacts {
    /// Each function returns the event to send to the page.
    fn down(&mut self, id: u32, x: f64, y: f64) -> serde_json::Value {
        self.0.retain(|contact| contact.0 != id);
        self.0.push((id, x, y));
        self.event("touchStart")
    }

    fn moved(&mut self, id: u32, x: f64, y: f64) -> Option<serde_json::Value> {
        let contact = self.0.iter_mut().find(|contact| contact.0 == id)?;
        if (contact.1, contact.2) == (x, y) {
            return None;
        }
        (contact.1, contact.2) = (x, y);
        Some(self.event("touchMove"))
    }

    fn up(&mut self, id: u32, is_cancelled: bool) -> Option<serde_json::Value> {
        let index = self.0.iter().position(|contact| contact.0 == id)?;
        self.0.remove(index);
        // The page compares with the previous event: a missing finger was lifted.
        Some(self.event(match (self.0.is_empty(), is_cancelled) {
            (false, _) => "touchMove",
            (true, false) => "touchEnd",
            (true, true) => "touchCancel",
        }))
    }

    fn event(&self, kind: &str) -> serde_json::Value {
        let points: Vec<_> = self.0.iter().map(|(id, x, y)| json!({ "id": id, "x": x, "y": y })).collect();
        json!({ "type": kind, "touchPoints": points })
    }
}

/// Covers the page of the deck. Runs on the thread of the window, once per window.
pub fn cover(deck: isize, controller: &ICoreWebView2Controller) -> windows::core::Result<()> {
    static REGISTER: Once = Once::new();
    let deck = deck as HWND;
    // SAFETY: the calls receive valid pointers, and the surface belongs to the new window until it is destroyed.
    unsafe {
        let page = controller.CoreWebView2()?;
        let module = GetModuleHandleW(std::ptr::null());
        REGISTER.call_once(|| {
            RegisterClassExW(&WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(procedure),
                hInstance: module,
                hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
                lpszClassName: CLASS.as_ptr(),
                ..Default::default()
            });
        });
        let mut area = RECT::default();
        GetClientRect(deck, &mut area);
        let window = CreateWindowExW(
            WS_EX_LAYERED,
            CLASS.as_ptr(),
            std::ptr::null(),
            WS_CHILD | WS_VISIBLE,
            0,
            0,
            area.right,
            area.bottom,
            deck,
            std::ptr::null_mut(),
            module,
            std::ptr::null(),
        );
        if window.is_null() {
            return Err(windows::core::Error::from_thread());
        }
        let surface = Box::new(RefCell::new(Surface { page, contacts: Contacts::default() }));
        SetWindowLongPtrW(window, GWLP_USERDATA, Box::into_raw(surface) as isize);
        // One step above fully transparent: Windows still sends it the touches, the eye sees nothing.
        SetLayeredWindowAttributes(window, 0, 1, LWA_ALPHA);
        SetWindowPos(window, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        // The page shows its own feedback: no ripple nor "right click" square from Windows.
        let off = 0_i32;
        for feedback in [
            FEEDBACK_TOUCH_CONTACTVISUALIZATION,
            FEEDBACK_TOUCH_TAP,
            FEEDBACK_TOUCH_DOUBLETAP,
            FEEDBACK_TOUCH_PRESSANDHOLD,
            FEEDBACK_TOUCH_RIGHTTAP,
        ] {
            SetWindowFeedbackSetting(window, feedback, 0, size_of::<i32>() as u32, (&raw const off).cast());
        }
        SetPropW(deck, DECK_PROPERTY.as_ptr(), 1 as _);
    }
    if let Err(error) = disable_edge_swipes(deck as isize) {
        log::warn!("swipes from the edge stay active: {error}");
    }
    Ok(())
}

/// Keeps the surface as large as the deck.
pub fn resize(deck: isize) {
    // SAFETY: plain calls on windows of this program.
    unsafe {
        let window = FindWindowExW(deck as HWND, std::ptr::null_mut(), CLASS.as_ptr(), std::ptr::null());
        if window.is_null() {
            return;
        }
        let mut area = RECT::default();
        GetClientRect(deck as HWND, &mut area);
        SetWindowPos(window, HWND_TOP, 0, 0, area.right, area.bottom, SWP_NOACTIVATE);
    }
}

/// Swiping from the edge would open the notification centre in the middle of a game.
fn disable_edge_swipes(deck: isize) -> windows::core::Result<()> {
    use windows::Win32::{
        Foundation::{HWND, PROPERTYKEY},
        System::Com::StructuredStorage::PROPVARIANT,
        UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow},
    };
    // System.EdgeGesture.DisableTouchWhenFullscreen
    let key = PROPERTYKEY { fmtid: windows::core::GUID::from_u128(0x32ce38b2_2c9a_41b1_9bc5_b3784394aa44), pid: 2 };
    // SAFETY: the window belongs to this program.
    unsafe {
        let store: IPropertyStore = SHGetPropertyStoreForWindow(HWND(deck as _))?;
        store.SetValue(&key, &PROPVARIANT::from(true))?;
        store.Commit()
    }
}

unsafe extern "system" fn procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: the pointer is the surface made in `cover`, freed only below, when the window goes away.
    unsafe {
        let surface = GetWindowLongPtrW(window, GWLP_USERDATA) as *mut RefCell<Surface>;
        match message {
            WM_NCDESTROY if !surface.is_null() => {
                SetWindowLongPtrW(window, GWLP_USERDATA, 0);
                drop(Box::from_raw(surface));
            }
            // A touch never makes the deck the active window.
            WM_POINTERACTIVATE => return PA_NOACTIVATE as LRESULT,
            WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT,
            WM_ERASEBKGND => return 1,
            _ if !surface.is_null() => {
                if let Some(result) = handle(window, &*surface, message, wparam, lparam) {
                    return result;
                }
            }
            _ => {}
        }
        DefWindowProcW(window, message, wparam, lparam)
    }
}

/// None: Windows does its usual work. Pointer messages must never get there: that is what moves the cursor.
fn handle(window: HWND, surface: &RefCell<Surface>, message: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
    let finger = (wparam & 0xffff) as u32;
    let is_touching = (wparam >> 16) as u32 & POINTER_MESSAGE_FLAG_INCONTACT != 0;
    let mut surface = surface.try_borrow_mut().ok()?;
    let contacts = &mut surface.contacts;
    let event = match message {
        WM_POINTERDOWN => {
            let (x, y) = place(window, lparam, true);
            Some(contacts.down(finger, x, y))
        }
        WM_POINTERUPDATE if is_touching => {
            let (x, y) = place(window, lparam, true);
            contacts.moved(finger, x, y)
        }
        WM_POINTERUP => contacts.up(finger, false),
        WM_POINTERCAPTURECHANGED => contacts.up(finger, true),
        WM_POINTERUPDATE => None,

        // The mouse works like one more finger.
        WM_LBUTTONDOWN => {
            // SAFETY: a plain call on this window.
            unsafe { SetCapture(window) };
            let (x, y) = place(window, lparam, false);
            Some(contacts.down(MOUSE, x, y))
        }
        WM_MOUSEMOVE => {
            let (x, y) = place(window, lparam, false);
            contacts.moved(MOUSE, x, y)
        }
        WM_LBUTTONUP => {
            let event = contacts.up(MOUSE, false);
            surface.send(event);
            drop(surface);
            // SAFETY: a plain call. It sends WM_CAPTURECHANGED at once, hence the `drop`.
            unsafe { ReleaseCapture() };
            return Some(0);
        }
        WM_CAPTURECHANGED => contacts.up(MOUSE, true),
        _ => return None,
    };
    surface.send(event);
    Some(0)
}

impl Surface {
    fn send(&self, event: Option<serde_json::Value>) {
        let Some(event) = event else { return };
        let done = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|status, _| {
            if let Err(error) = status {
                log::warn!("touch not sent to the page: {error}");
            }
            Ok(())
        }));
        let parameters = HSTRING::from(event.to_string());
        // SAFETY: both texts outlive the call, and this is the thread of the page.
        let sent = unsafe { self.page.CallDevToolsProtocolMethod(w!("Input.dispatchTouchEvent"), &parameters, &done) };
        if let Err(error) = sent {
            log::warn!("touch not sent to the page: {error}");
        }
    }
}

/// Position in the pixels of the page. Pointer messages give it on the whole desktop.
fn place(window: HWND, lparam: LPARAM, is_on_desktop: bool) -> (f64, f64) {
    let mut point = POINT { x: i32::from(lparam as i16), y: i32::from((lparam >> 16) as i16) };
    // SAFETY: plain queries on this window.
    let scale = unsafe {
        if is_on_desktop {
            ScreenToClient(window, &mut point);
        }
        f64::from(GetDpiForWindow(window).max(1)) / 96.0
    };
    (f64::from(point.x) / scale, f64::from(point.y) / scale)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_several_fingers() {
        let mut contacts = Contacts::default();
        let ids = |event: &serde_json::Value| {
            let points = event["touchPoints"].as_array().unwrap();
            points.iter().map(|point| point["id"].as_u64().unwrap()).collect::<Vec<_>>()
        };
        assert_eq!(contacts.down(7, 1.0, 2.0)["type"], "touchStart");
        assert_eq!(ids(&contacts.down(8, 5.0, 5.0)), [7, 8]);
        assert!(contacts.moved(7, 1.0, 2.0).is_none(), "nothing new to say");
        assert!(contacts.moved(9, 1.0, 2.0).is_none(), "this finger never went down");
        assert_eq!(contacts.moved(7, 3.0, 2.0).unwrap()["touchPoints"][0]["x"], 3.0);
        let first_up = contacts.up(7, false).unwrap();
        assert_eq!((first_up["type"].as_str(), ids(&first_up)), (Some("touchMove"), vec![8]));
        assert_eq!(contacts.up(8, false).unwrap()["type"], "touchEnd");
        assert!(contacts.up(8, true).is_none());
        contacts.down(1, 0.0, 0.0);
        assert_eq!(contacts.up(1, true).unwrap()["type"], "touchCancel");
    }
}
