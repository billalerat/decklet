//! Runs the program of a plugin, and makes sure it never outlives the app.

use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use anyhow::{Context, Result, bail};
use tokio::process::{Child, Command};

use super::manifest::{Entry, Manifest};

const MIN_NODE_VERSION: u32 = 20;
const MAX_LOG_BYTES: u64 = 1024 * 1024;

/// The four arguments of the Stream Deck SDK.
pub struct Registration {
    pub port: u16,
    pub uuid: String,
    pub info: String,
}

pub async fn spawn(manifest: &Manifest, registration: &Registration, log: &Path) -> Result<Child> {
    let root = dunce::simplified(&manifest.root);
    let mut command = match &manifest.entry {
        Entry::Node(script) => {
            let mut command = Command::new(find_node().await?);
            // Same options as the official software.
            command.args(["--enable-source-maps", "--no-global-search-paths"]).arg(dunce::simplified(script));
            command
        }
        Entry::Program(path) => Command::new(dunce::simplified(path)),
        Entry::Page(_) => bail!("a page is not a program"),
    };
    let output = open_log(log)?;
    command
        .args(["-port", &registration.port.to_string()])
        .args(["-pluginUUID", &registration.uuid])
        .args(["-registerEvent", "registerPlugin"])
        .args(["-info", &registration.info])
        // The official SDK reads its manifest from the current folder.
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(output.try_clone()?)
        .stderr(output)
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let child = command.spawn().context("Le programme du plugin ne démarre pas")?;
    #[cfg(windows)]
    job::adopt(&child);
    Ok(child)
}

async fn find_node() -> Result<PathBuf> {
    let mut candidates = vec![PathBuf::from("node")];
    if cfg!(windows) {
        candidates.extend(std::env::var_os("ProgramFiles").map(|folder| Path::new(&folder).join("nodejs/node.exe")));
    } else {
        // Apps started from the desktop often get a minimal PATH.
        candidates.extend(["/usr/local/bin/node", "/opt/homebrew/bin/node", "/usr/bin/node"].map(PathBuf::from));
    }
    for candidate in candidates {
        let mut command = Command::new(&candidate);
        command.arg("--version").stdin(Stdio::null()).kill_on_drop(true);
        #[cfg(windows)]
        command.creation_flags(0x0800_0000);
        let Ok(Ok(output)) = tokio::time::timeout(Duration::from_secs(10), command.output()).await else { continue };
        let version = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        let major = version.trim_start_matches('v').split('.').next().and_then(|major| major.parse::<u32>().ok());
        match major {
            Some(major) if major >= MIN_NODE_VERSION => return Ok(candidate),
            Some(_) => bail!("Node.js {version} est trop ancien : installe la version {MIN_NODE_VERSION} ou plus."),
            None => {}
        }
    }
    bail!("Ce plugin a besoin de Node.js, qui n’est pas installé (nodejs.org).")
}

fn open_log(path: &Path) -> Result<File> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    if fs::metadata(path).is_ok_and(|file| file.len() > MAX_LOG_BYTES) {
        let _ = fs::rename(path, path.with_extension("old.log"));
    }
    OpenOptions::new().create(true).append(true).open(path).context("Journal du plugin inaccessible")
}

pub fn write_log(path: &Path, message: &str) -> io::Result<()> {
    writeln!(OpenOptions::new().create(true).append(true).open(path)?, "{message}")
}

/// Windows does not stop children with their parent. A job does, even if the app crashes.
#[cfg(windows)]
mod job {
    use std::{ffi::c_void, ptr, sync::OnceLock};

    use tokio::process::Child;
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JobObjectExtendedLimitInformation, SetInformationJobObject,
    };

    /// Kept open for the life of the app: Windows closes it when the app ends.
    static JOB: OnceLock<usize> = OnceLock::new();

    pub fn adopt(child: &Child) {
        let Some(process) = child.raw_handle() else { return };
        let job = *JOB.get_or_init(create);
        // SAFETY: both handles are valid, `child` owns the process one during the call.
        let adopted = unsafe { AssignProcessToJobObject(job as *mut c_void, process as *mut c_void) };
        if adopted == 0 {
            log::warn!("plugin not tied to the app: {}", std::io::Error::last_os_error());
        }
    }

    fn create() -> usize {
        // SAFETY: the struct is plain data, zero is a valid value, and the size matches.
        unsafe {
            let job = CreateJobObjectW(ptr::null(), ptr::null());
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            // Breakaway: programs that a plugin starts for the user must survive.
            limits.BasicLimitInformation.LimitFlags =
                JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK;
            SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            );
            job as usize
        }
    }
}
