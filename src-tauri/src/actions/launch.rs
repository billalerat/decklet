use std::{path::PathBuf, process::Stdio, time::Duration};

use serde::Deserialize;

use super::ActionResult;

/// A command that fails this quickly is reported. After that it is considered started.
const FAILURE_WINDOW: Duration = Duration::from_secs(2);

#[derive(Deserialize)]
#[serde(tag = "mode", rename_all = "camelCase")]
pub enum Settings {
    /// A program, a shortcut or a document, opened like a double-click.
    App {
        #[serde(default)]
        path: String,
        #[serde(default)]
        args: String,
    },
    /// A line for the system shell.
    Command {
        #[serde(default)]
        command: String,
    },
}

pub async fn run(settings: Settings) -> ActionResult {
    match settings {
        Settings::App { path, args } => launch_app(&path, args).await,
        Settings::Command { command } => run_command(&command).await,
    }
}

async fn launch_app(path: &str, args: String) -> ActionResult {
    // "Copy as path" in the Windows explorer adds quotes.
    let path = PathBuf::from(path.trim().trim_matches('"'));
    if path.as_os_str().is_empty() {
        return Err("Choisis un programme.".into());
    }
    if path.is_absolute() && !path.exists() {
        return Err(format!("Fichier introuvable : {}", path.display()));
    }
    open(path, args).await?;
    Ok("Application lancée.".into())
}

/// Opens a file or an address with the program registered for it.
pub async fn open(target: PathBuf, args: String) -> Result<(), String> {
    tokio::task::spawn_blocking(move || platform::open(&target, args.trim()))
        .await
        .map_err(|error| error.to_string())?
}

/// Opens the task manager of Windows.
pub async fn task_manager() -> ActionResult {
    if !cfg!(windows) {
        return Err("Disponible sous Windows seulement.".into());
    }
    open("taskmgr.exe".into(), String::new()).await?;
    Ok("Gestionnaire des tâches ouvert.".into())
}

async fn run_command(command: &str) -> ActionResult {
    let command = command.trim();
    if command.is_empty() {
        return Err("Écris une commande.".into());
    }
    let mut child = platform::shell(command)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("Lancement impossible : {error}"))?;
    match tokio::time::timeout(FAILURE_WINDOW, child.wait()).await {
        Ok(Ok(status)) if status.success() => Ok("Commande terminée.".into()),
        Ok(Ok(status)) => Err(match status.code() {
            Some(code) => format!("La commande a échoué (code {code})."),
            None => "La commande a été interrompue.".into(),
        }),
        Ok(Err(error)) => Err(error.to_string()),
        // Still running: it keeps going on its own, even after Decklet quits.
        Err(_) => Ok("Commande lancée.".into()),
    }
}

#[cfg(windows)]
mod platform {
    use std::{ffi::OsStr, os::windows::ffi::OsStrExt, path::Path, ptr};

    use tokio::process::Command;
    use windows_sys::Win32::{
        System::Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize},
        UI::{
            Shell::{SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW},
            WindowsAndMessaging::SW_SHOWNORMAL,
        },
    };

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    /// ShellExecute rather than CreateProcess: it also handles shortcuts, documents, and
    /// programs that ask for administrator rights.
    pub fn open(path: &Path, args: &str) -> Result<(), String> {
        let file = wide(path.as_os_str());
        let args = wide(OsStr::new(args));
        let folder = path.parent().filter(|folder| folder.is_dir()).map(|folder| wide(folder.as_os_str()));

        // SAFETY: the strings are null-terminated and outlive the call, `cbSize` matches the
        // struct, and COM is released only if this thread initialised it.
        unsafe {
            let com = CoInitializeEx(ptr::null(), (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32);
            let mut info: SHELLEXECUTEINFOW = std::mem::zeroed();
            info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
            info.fMask = SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI;
            info.lpFile = file.as_ptr();
            info.lpParameters = args.as_ptr();
            info.lpDirectory = folder.as_ref().map_or(ptr::null(), |folder| folder.as_ptr());
            info.nShow = SW_SHOWNORMAL;
            let opened = ShellExecuteExW(&mut info) != 0;
            let error = std::io::Error::last_os_error();
            if com >= 0 {
                CoUninitialize();
            }
            if opened { Ok(()) } else { Err(format!("Lancement impossible : {error}")) }
        }
    }

    pub fn shell(command: &str) -> Command {
        let mut shell = Command::new("cmd.exe");
        // Raw: cmd has its own quoting rules. /S strips exactly the outer quotes.
        shell.raw_arg(format!("/D /S /C \"{command}\"")).creation_flags(CREATE_NO_WINDOW);
        shell
    }

    fn wide(text: &OsStr) -> Vec<u16> {
        text.encode_wide().chain([0]).collect()
    }
}

#[cfg(not(windows))]
mod platform {
    use std::path::Path;

    use tokio::process::Command;

    pub fn open(path: &Path, args: &str) -> Result<(), String> {
        let failed = |error: std::io::Error| format!("Lancement impossible : {error}");
        if args.is_empty() {
            return open::that_detached(path).map_err(failed);
        }
        std::process::Command::new(path).args(args.split_whitespace()).spawn().map(drop).map_err(failed)
    }

    pub fn shell(command: &str) -> Command {
        let mut shell = Command::new("/bin/sh");
        shell.arg("-c").arg(command);
        shell
    }
}

#[cfg(all(test, windows))]
mod tests {
    use std::{fs, time::Duration};

    use super::*;

    fn command(command: String) -> Settings {
        Settings::Command { command }
    }

    #[tokio::test]
    async fn runs_a_command_with_quotes_and_reports_failures() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("un fichier.txt");
        run(command(format!("echo bonjour> \"{}\"", file.display()))).await.unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap().trim(), "bonjour");
        assert!(run(command("exit 3".into())).await.unwrap_err().contains("code 3"));
    }

    #[tokio::test]
    async fn does_not_wait_for_long_commands() {
        let message = run(command("ping -n 5 127.0.0.1".into())).await.unwrap();
        assert_eq!(message, "Commande lancée.");
    }

    #[tokio::test]
    async fn launches_a_program_with_arguments_in_its_folder() {
        let folder = tempfile::tempdir().unwrap();
        let script = folder.path().join("mon script.cmd");
        fs::write(&script, "@echo %~1> result.txt\r\n@exit\r\n").unwrap();
        let settings = Settings::App { path: format!("\"{}\"", script.display()), args: "\"deux mots\"".into() };
        run(settings).await.unwrap();
        let result = folder.path().join("result.txt");
        for _ in 0..100 {
            if fs::read_to_string(&result).is_ok_and(|text| text.trim() == "deux mots") {
                tokio::time::sleep(Duration::from_millis(200)).await; // lets the script leave its folder
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("the script did not run");
    }

    #[tokio::test]
    async fn explains_a_missing_program() {
        let settings = Settings::App { path: r"C:\nope\nope.exe".into(), args: String::new() };
        assert!(run(settings).await.unwrap_err().contains("introuvable"));
    }
}
