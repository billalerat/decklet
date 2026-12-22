//! `discord.json`: the application identifier, which is public, and the tokens, which are
//! encrypted for the current Windows user.

use std::{fs, io, path::PathBuf};

use anyhow::Result;
use base64::{Engine, prelude::BASE64_STANDARD};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::oauth::Tokens;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Account {
    pub client_id: String,
    pub tokens: Option<Tokens>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Stored {
    client_id: String,
    tokens: Option<String>,
}

pub struct Vault(pub PathBuf);

impl Vault {
    /// An unreadable file only means connecting again: never an error for the user.
    pub fn load(&self) -> Account {
        let stored = match fs::read(&self.0) {
            Ok(data) => serde_json::from_slice::<Stored>(&data).map_err(anyhow::Error::from),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Account::default(),
            Err(error) => Err(error.into()),
        };
        let stored = match stored {
            Ok(stored) => stored,
            Err(error) => {
                log::error!("discord account not read: {error:#}");
                return Account::default();
            }
        };
        let tokens = stored.tokens.and_then(|text| {
            let open = || -> Result<Tokens> {
                Ok(serde_json::from_slice(&protection::open(&BASE64_STANDARD.decode(text)?)?)?)
            };
            open().inspect_err(|error| log::warn!("discord tokens unusable: {error:#}")).ok()
        });
        Account { client_id: stored.client_id, tokens }
    }

    pub fn save(&self, account: &Account) -> Result<()> {
        let tokens = match &account.tokens {
            Some(tokens) => Some(BASE64_STANDARD.encode(protection::seal(&serde_json::to_vec(tokens)?)?)),
            None => None,
        };
        let stored = Stored { client_id: account.client_id.clone(), tokens };
        let temporary = self.0.with_extension(format!("{}.partial", Uuid::new_v4()));
        let result = write_private(&temporary, &serde_json::to_vec_pretty(&stored)?)
            .and_then(|()| fs::rename(&temporary, &self.0));
        if result.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        Ok(result?)
    }
}

#[cfg(windows)]
fn write_private(path: &std::path::Path, data: &[u8]) -> io::Result<()> {
    fs::write(path, data)
}

#[cfg(unix)]
fn write_private(path: &std::path::Path, data: &[u8]) -> io::Result<()> {
    use std::{io::Write, os::unix::fs::OpenOptionsExt};
    fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path)?.write_all(data)
}

/// Windows Data Protection: only the same user, on the same PC, can read the result.
#[cfg(windows)]
mod protection {
    use std::{io, ptr, slice};

    use anyhow::Result;
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::Cryptography::{
            CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
        },
    };

    pub fn seal(data: &[u8]) -> Result<Vec<u8>> {
        // SAFETY: see `run`.
        run(data, |input, output| unsafe {
            CryptProtectData(input, ptr::null(), ptr::null(), ptr::null(), ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, output)
        })
    }

    pub fn open(data: &[u8]) -> Result<Vec<u8>> {
        // SAFETY: see `run`.
        run(data, |input, output| unsafe {
            CryptUnprotectData(
                input,
                ptr::null_mut(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                output,
            )
        })
    }

    fn run(
        data: &[u8],
        call: impl FnOnce(*const CRYPT_INTEGER_BLOB, *mut CRYPT_INTEGER_BLOB) -> i32,
    ) -> Result<Vec<u8>> {
        let input = CRYPT_INTEGER_BLOB { cbData: u32::try_from(data.len())?, pbData: data.as_ptr().cast_mut() };
        let mut output = CRYPT_INTEGER_BLOB { cbData: 0, pbData: ptr::null_mut() };
        // The functions only read `input`, which outlives the call.
        if call(&input, &mut output) == 0 {
            return Err(io::Error::last_os_error().into());
        }
        // SAFETY: on success, Windows allocated `cbData` bytes that are ours to free.
        unsafe {
            let result = slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
            LocalFree(output.pbData.cast());
            Ok(result)
        }
    }
}

/// Elsewhere, the file is only readable by its owner.
#[cfg(not(windows))]
mod protection {
    use anyhow::Result;

    pub fn seal(data: &[u8]) -> Result<Vec<u8>> {
        Ok(data.to_vec())
    }

    pub fn open(data: &[u8]) -> Result<Vec<u8>> {
        Ok(data.to_vec())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn keeps_tokens_unreadable_on_disk() {
        let folder = tempfile::tempdir().unwrap();
        let vault = Vault(folder.path().join("discord.json"));
        assert_eq!(vault.load(), Account::default());
        let tokens = json!({ "access": "secret-access", "refresh": "secret-refresh", "expires": 1 });
        let account =
            Account { client_id: "123".into(), tokens: Some(serde_json::from_value(tokens).unwrap()) };
        vault.save(&account).unwrap();
        assert_eq!(vault.load(), account);
        #[cfg(windows)]
        {
            let text = fs::read_to_string(&vault.0).unwrap();
            let sealed: serde_json::Value = serde_json::from_str(&text).unwrap();
            let sealed = BASE64_STANDARD.decode(sealed["tokens"].as_str().unwrap()).unwrap();
            assert!(!sealed.windows(6).any(|part| part == b"secret"));
        }
        fs::write(&vault.0, "{ broken").unwrap();
        assert_eq!(vault.load(), Account::default());
    }
}
