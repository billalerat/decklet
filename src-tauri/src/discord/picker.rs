//! Chooses a screen in the sharing window of Discord, through Windows accessibility: Discord has
//! no command for it. Neither the mouse nor the keyboard is used.
//!
//! The window is recognised by its shape, not by its words, which depend on the language: a
//! dialog with three tabs (applications, screens, devices), then one button per source.

use std::{
    thread,
    time::{Duration, Instant},
};

use windows::{
    Win32::{
        Foundation::HWND,
        System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize},
        UI::Accessibility::{
            CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationInvokePattern,
            IUIAutomationSelectionItemPattern, TreeScope_Descendants, UIA_ButtonControlTypeId, UIA_CONTROLTYPE_ID,
            UIA_ControlTypePropertyId, UIA_InvokePatternId, UIA_SelectionItemPatternId, UIA_TabControlTypeId,
            UIA_TabItemControlTypeId, UIA_WindowControlTypeId,
        },
    },
    core::Result,
};

use crate::windows_list;

const TIMEOUT: Duration = Duration::from_secs(8);
/// Windows pauses the drawing of hidden windows: the sharing window then never appears.
const SHOW_AFTER: Duration = Duration::from_millis(900);
const POLL: Duration = Duration::from_millis(120);
const TABS: usize = 3;
const SCREENS_TAB: usize = 1;

pub struct Outcome {
    /// False when the sharing window never came.
    pub found_window: bool,
    pub chosen: bool,
}

/// Blocking. `is_discord` tells which processes may be looked at.
pub fn choose_screen(number: usize, is_discord: impl Fn(u32) -> bool) -> std::result::Result<Outcome, String> {
    // SAFETY: COM is released only if this thread initialised it, after every object is dropped.
    unsafe {
        let com = CoInitializeEx(None, COINIT_MULTITHREADED);
        let result = search(number, is_discord);
        if com.is_ok() {
            CoUninitialize();
        }
        result.map_err(|error| format!("Choix de l’écran impossible : {error}"))
    }
}

unsafe fn search(number: usize, is_discord: impl Fn(u32) -> bool) -> Result<Outcome> {
    unsafe {
        let automation: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
        let start = Instant::now();
        let previous = windows_list::front();
        let mut is_shown = false;
        let mut found_window = false;
        while start.elapsed() < TIMEOUT {
            let windows: Vec<_> =
                windows_list::all().into_iter().filter(|window| is_discord(window.process)).collect();
            if !found_window && !is_shown && start.elapsed() > SHOW_AFTER {
                is_shown = true;
                windows.iter().for_each(|window| windows_list::bring_to_front(window.handle));
            }
            for window in &windows {
                // Discord redraws this window while it is read: any error only means trying again.
                let mut pages = windows_list::page_handles(window.handle).into_iter();
                let dialog = pages.find_map(|page| find_dialog(&automation, HWND(page as _)).ok().flatten());
                let Some(dialog) = dialog else { continue };
                found_window = true;
                if matches!(choose(&automation, &dialog, number), Ok(true)) {
                    // Back to what the user was doing.
                    if previous != 0 && previous != window.handle {
                        windows_list::bring_to_front(previous);
                    }
                    return Ok(Outcome { found_window, chosen: true });
                }
            }
            thread::sleep(POLL);
        }
        Ok(Outcome { found_window, chosen: false })
    }
}

struct Dialog {
    tabs: Vec<IUIAutomationElement>,
    /// Holds the tabs and the sources.
    content: IUIAutomationElement,
}

unsafe fn find_dialog(automation: &IUIAutomation, window: HWND) -> Result<Option<Dialog>> {
    unsafe {
        let root = automation.ElementFromHandle(window)?;
        for list in descendants(automation, &root, UIA_TabControlTypeId)? {
            let tabs = descendants(automation, &list, UIA_TabItemControlTypeId)?;
            if tabs.len() == TABS && is_in_dialog(automation, &list, &root)? {
                let content = automation.RawViewWalker()?.GetParentElement(&list)?;
                return Ok(Some(Dialog { tabs, content }));
            }
        }
        Ok(None)
    }
}

/// Other parts of Discord have tabs too, but not inside a dialog.
unsafe fn is_in_dialog(
    automation: &IUIAutomation,
    element: &IUIAutomationElement,
    root: &IUIAutomationElement,
) -> Result<bool> {
    unsafe {
        let walker = automation.RawViewWalker()?;
        let mut current = element.clone();
        for _ in 0..8 {
            current = walker.GetParentElement(&current)?;
            if automation.CompareElements(&current, root)?.as_bool() {
                return Ok(false);
            }
            if current.CurrentControlType()? == UIA_WindowControlTypeId {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

/// Returns true once the button of the screen was pressed.
unsafe fn choose(automation: &IUIAutomation, dialog: &Dialog, number: usize) -> Result<bool> {
    unsafe {
        let tab: IUIAutomationSelectionItemPattern =
            dialog.tabs[SCREENS_TAB].GetCurrentPatternAs(UIA_SelectionItemPatternId)?;
        if !tab.CurrentIsSelected()?.as_bool() {
            tab.Select()?;
            return Ok(false); // the screens appear a little later
        }
        let mut names = Vec::new();
        let mut buttons = Vec::new();
        for button in descendants(automation, &dialog.content, UIA_ButtonControlTypeId)? {
            // The quality button opens a menu, and cannot be pressed this way.
            if let Ok(press) = button.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId) {
                names.push(button.CurrentName()?.to_string());
                buttons.push(press);
            }
        }
        match find_screen(&names, number) {
            Some(index) => {
                buttons[index].Invoke()?;
                Ok(true)
            }
            None => Ok(false),
        }
    }
}

/// Screens are called "Écran 1", "Screen 1"… Nothing is pressed unless every name looks like
/// that: right after changing tab, the applications can still be there.
fn find_screen(names: &[String], number: usize) -> Option<usize> {
    let split = |name: &str| {
        let word = name.trim_end_matches(|c: char| c.is_ascii_digit());
        Some((word.to_owned(), name[word.len()..].parse::<usize>().ok()?))
    };
    let screens: Vec<_> = names.iter().map(|name| split(name)).collect::<Option<_>>()?;
    let (word, _) = screens.first()?;
    if screens.iter().any(|(other, _)| other != word) {
        return None;
    }
    screens.iter().position(|(_, found)| *found == number)
}

unsafe fn descendants(
    automation: &IUIAutomation,
    element: &IUIAutomationElement,
    kind: UIA_CONTROLTYPE_ID,
) -> Result<Vec<IUIAutomationElement>> {
    unsafe {
        let condition = automation.CreatePropertyCondition(UIA_ControlTypePropertyId, &kind.0.into())?;
        let found = element.FindAll(TreeScope_Descendants, &condition)?;
        (0..found.Length()?).map(|index| found.GetElement(index)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::find_screen;

    #[test]
    fn only_picks_real_screens() {
        let names = |list: &[&str]| list.iter().map(|name| (*name).to_owned()).collect::<Vec<_>>();
        let screens = names(&["Écran\u{a0}1", "Écran\u{a0}2", "Écran\u{a0}3"]);
        assert_eq!(find_screen(&screens, 2), Some(1));
        assert_eq!(find_screen(&screens, 4), None);
        assert_eq!(find_screen(&names(&["Decklet", "Vidéo 1"]), 1), None);
        assert_eq!(find_screen(&names(&["Jeu 1", "Vidéo 2"]), 1), None);
        assert_eq!(find_screen(&[], 1), None);
    }
}
