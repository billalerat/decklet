//! Starting with Windows: a value in the `Run` key of the current user, as the Windows settings show it.

use windows_sys::Win32::{
    Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS},
    System::Registry::{HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW},
};

/// Given to the program when Windows starts it: no editor window then.
pub const HIDDEN: &str = "--hidden";

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE: &str = "Decklet";

pub fn is_enabled() -> bool {
    has_value(RUN_KEY)
}

pub fn set_enabled(enabled: bool) -> Result<(), String> {
    let program = std::env::current_exe().map_err(|error| error.to_string())?;
    let command = enabled.then(|| format!("\"{}\" {HIDDEN}", program.display()));
    set_value(RUN_KEY, command.as_deref())
}

fn has_value(key: &str) -> bool {
    let (key, value) = (wide(key), wide(VALUE));
    let null = std::ptr::null_mut();
    // SAFETY: both texts end with a zero, and nothing is written without a buffer.
    unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), value.as_ptr(), RRF_RT_REG_SZ, null, null.cast(), null.cast()) == ERROR_SUCCESS }
}

fn set_value(key: &str, content: Option<&str>) -> Result<(), String> {
    let (key, value) = (wide(key), wide(VALUE));
    // SAFETY: the texts end with a zero, and the size of the content is given in bytes.
    let status = unsafe {
        match content.map(wide) {
            Some(text) => {
                let size = size_of_val(text.as_slice()) as u32;
                RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), value.as_ptr(), REG_SZ, text.as_ptr().cast(), size)
            }
            None => match RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), value.as_ptr()) {
                ERROR_FILE_NOT_FOUND => ERROR_SUCCESS,
                status => status,
            },
        }
    };
    if status == ERROR_SUCCESS { Ok(()) } else { Err(std::io::Error::from_raw_os_error(status as i32).to_string()) }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_and_removes_the_value() {
        let key = format!(r"Software\Decklet-test-{}", std::process::id());
        assert!(!has_value(&key));
        set_value(&key, None).unwrap();
        set_value(&key, Some("\"C:\\été\\decklet.exe\" --hidden")).unwrap();
        assert!(has_value(&key));
        set_value(&key, None).unwrap();
        assert!(!has_value(&key));
        let name = wide(&key);
        // SAFETY: the text ends with a zero.
        unsafe { windows_sys::Win32::System::Registry::RegDeleteKeyW(HKEY_CURRENT_USER, name.as_ptr()) };
    }
}
