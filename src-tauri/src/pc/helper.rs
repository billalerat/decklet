//! What only an administrator may read: the temperature and the power of the processor, through the
//! PawnIO driver, and the images per second of the games (`frames.rs`).
//!
//! Decklet stays an ordinary program: otherwise, every game it opens would be an administrator too. A copy
//! of it, in "Program Files" where only administrators can write, runs as a task of Windows and does
//! nothing but this. When Decklet asks, it leaves a few numbers in a memory that programs may read, and
//! only it may write. When nobody asks, it sleeps.

use std::{
    ffi::c_void,
    fs,
    mem::transmute,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    ptr::null_mut,
    sync::atomic::{AtomicU32, AtomicU64, Ordering},
    time::{Duration, Instant},
};

use windows_sys::{
    Win32::{
        Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, ERROR_CANCELLED, GetLastError, HANDLE, INVALID_HANDLE_VALUE, LocalFree, WAIT_OBJECT_0, WAIT_TIMEOUT},
        Security::{Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW, SECURITY_ATTRIBUTES},
        Storage::FileSystem::{MOVEFILE_DELAY_UNTIL_REBOOT, MoveFileExW},
        System::{
            Com::CoTaskMemFree,
            LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
            Memory::{CreateFileMappingW, FILE_MAP_READ, FILE_MAP_WRITE, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile, OpenFileMappingW, PAGE_READWRITE, UnmapViewOfFile},
            SystemInformation::GetTickCount64,
            Threading::{CREATE_NO_WINDOW, CreateEventW, EVENT_MODIFY_STATE, GetExitCodeProcess, INFINITE, OpenEventW, SetEvent, WaitForMultipleObjects, WaitForSingleObject},
        },
        UI::{
            Shell::{FOLDERID_ProgramFiles, FOLDERID_System, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, SHGetKnownFolderPath, ShellExecuteExW},
            WindowsAndMessaging::SW_HIDE,
        },
    },
    core::GUID,
    s, w,
};

use super::{
    frames::{Listener, Rate},
    readings::Access,
};

const TASK: &str = "Decklet capteurs";
const PROGRAM: &str = "decklet-capteurs.exe";
const MEMORY: &str = r"Global\DeckletProcessor";
const ASK: &str = r"Global\DeckletProcessorAsk";
const ASK_IMAGES: &str = r"Global\DeckletImagesAsk";
/// To change with `Shared`: the copy in "Program Files" does not follow the updates of Decklet.
const VERSION: u32 = 2;
/// Who may do what (SDDL): Windows and administrators everything, the users read the numbers…
const MEMORY_RIGHTS: &str = "D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GR;;;AU)";
/// …and ask for new ones, from any ordinary program (medium integrity).
const ASK_RIGHTS: &str = "D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;0x00100002;;;AU)S:(ML;;NW;;;ME)";
const MAGIC: u32 = u32::from_le_bytes(*b"DKCP");
/// Reads the registers of Intel processors, and cannot write them. See `pawnio/LISEZMOI.txt`.
const MODULE: &[u8] = include_bytes!("../../pawnio/IntelMSR.bin");

const SERVE: &str = "--cpu-sensors";
const INSTALL: &str = "--install-cpu-sensors";
const REMOVE: &str = "--remove-cpu-sensors";

/// Why it could not be installed: the code this program ends with.
const NO_DRIVER: i32 = 10;
const NOT_READ: i32 = 11;
const NOT_COPIED: i32 = 12;
const NO_TASK: i32 = 13;

type Outcome<T = ()> = Result<T, i32>;

/// The jobs of an administrator. None for an ordinary start.
pub fn run_job(arguments: &[String]) -> Option<i32> {
    let result = match arguments.get(1)?.as_str() {
        SERVE => serve(Path::new(arguments.get(2).map_or("", String::as_str))),
        INSTALL => install(),
        REMOVE => remove(),
        _ => return None,
    };
    Some(result.err().unwrap_or(0))
}

/* ---------- Seen from Decklet ---------- */

#[repr(C)]
struct Shared {
    magic: AtomicU32,
    version: AtomicU32,
    /// The temperature, then the power, as two `f32`. Not a number: not known.
    values: AtomicU64,
    /// `GetTickCount64` when they were read.
    read_at: AtomicU64,
    /* Since version 2. A program of version 1 leaves zeros here. */
    /// 1 when PawnIO can read this processor.
    has_processor: AtomicU32,
    /// Odd while `images` changes.
    round: AtomicU32,
    images_at: AtomicU64,
    /// The programs that show the most images.
    images: [Images; 16],
}

#[repr(C)]
struct Images {
    process: AtomicU32,
    /// Two `f32`. Not a number: not known yet.
    per_second: AtomicU32,
    low: AtomicU32,
}

/// Two readings are a second apart.
const TOO_OLD: u64 = 5000;

/// Degrees and watts. Asks for the next ones at the same time.
pub fn read() -> Option<(f32, f32)> {
    let shared = View::open(MEMORY)?;
    ask(ASK);
    shared.latest(now())
}

fn ask(name: &str) -> bool {
    // SAFETY: the name ends with a zero, and the event is only used when it was opened.
    unsafe {
        let question = OpenEventW(EVENT_MODIFY_STATE, 0, wide(name).as_ptr());
        !question.is_null() && SetEvent(Owned(question).0) != 0
    }
}

/// The images per second of a program. Asks for the next ones at the same time.
pub fn read_images(process: u32) -> Option<Rate> {
    let shared = View::open(MEMORY)?;
    ask(ASK_IMAGES);
    shared.images_of(process, now())
}

/// Whether the installed program is recent enough.
pub fn can_count_images() -> bool {
    View::open(MEMORY).is_some_and(|shared| shared.version.load(Ordering::Relaxed) >= 2)
}

pub fn access() -> Access {
    let shared = View::open(MEMORY);
    let is_old = shared.as_ref().is_some_and(|shared| shared.version.load(Ordering::Relaxed) < VERSION);
    let is_ready = shared.is_some_and(|shared| shared.has_processor.load(Ordering::Relaxed) == 1);
    match () {
        () if is_old => Access::Old,
        () if is_ready => Access::Ready,
        () if !is_intel() => Access::Unsupported,
        () if library().is_none_or(|library| !library.exists()) => Access::NoDriver,
        () => Access::Off,
    }
}

/// Windows asks the user first. Waits until it is done.
pub fn change(enabled: bool) -> Result<(), String> {
    let program = std::env::current_exe().map_err(|error| error.to_string())?;
    let (program, arguments) = (wide(&program.to_string_lossy()), wide(if enabled { INSTALL } else { REMOVE }));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("runas"),
        lpFile: program.as_ptr(),
        lpParameters: arguments.as_ptr(),
        nShow: SW_HIDE,
        ..Default::default()
    };
    // SAFETY: every text ends with a zero and outlives the call.
    if unsafe { ShellExecuteExW(&mut info) } == 0 {
        return Err(match unsafe { GetLastError() } {
            ERROR_CANCELLED => "Tu as refusé l’autorisation : rien n’a changé.".into(),
            code => format!("Windows n’a pas pu demander l’autorisation (erreur {code})."),
        });
    }
    let job = Owned(info.hProcess);
    let mut code = 0;
    // SAFETY: the process is open, and the code has a place to go.
    unsafe {
        if WaitForSingleObject(job.0, 60_000) != WAIT_OBJECT_0 || GetExitCodeProcess(job.0, &mut code) == 0 {
            return Err("L’installation prend trop de temps.".into());
        }
    }
    match code as i32 {
        0 => Ok(()),
        NOT_READ => Err("Le programme de lecture ne démarre pas.".into()),
        NOT_COPIED => Err("Impossible de copier le programme dans « Program Files ».".into()),
        NO_TASK => Err("Windows a refusé la tâche planifiée.".into()),
        code => Err(format!("L’installation a échoué (code {code}).")),
    }
}

fn is_intel() -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        let vendor = std::arch::x86_64::__cpuid(0);
        [vendor.ebx, vendor.edx, vendor.ecx].map(u32::to_le_bytes).concat() == b"GenuineIntel"
    }
    #[cfg(not(target_arch = "x86_64"))]
    false
}

/* ---------- The jobs of an administrator ---------- */

fn install() -> Outcome {
    let decklet = std::env::current_exe().map_err(|_| NOT_COPIED)?;
    let home = home().ok_or(NOT_COPIED)?;
    tasks(&["/End", "/TN", TASK]);
    fs::create_dir_all(&home).map_err(|_| NOT_COPIED)?;
    let (program, definition) = (home.join(PROGRAM), home.join("tache.xml"));
    // The former one may take a moment to stop.
    let end = Instant::now() + Duration::from_secs(5);
    while fs::copy(&decklet, &program).is_err() {
        if Instant::now() > end {
            return Err(NOT_COPIED);
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    let text: Vec<u8> = std::iter::once(0xfeff).chain(definition_of(&program, &decklet).encode_utf16()).flat_map(u16::to_le_bytes).collect();
    fs::write(&definition, text).map_err(|_| NOT_COPIED)?;
    let is_registered = tasks(&["/Create", "/TN", TASK, "/XML", &definition.to_string_lossy(), "/F"]);
    let _ = fs::remove_file(&definition);
    if !(is_registered && tasks(&["/Run", "/TN", TASK])) {
        return Err(NO_TASK);
    }
    let end = Instant::now() + Duration::from_secs(8);
    while View::open(MEMORY).is_none() {
        if Instant::now() > end {
            return Err(NOT_READ);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(())
}

fn remove() -> Outcome {
    tasks(&["/End", "/TN", TASK]);
    clean()
}

fn clean() -> Outcome {
    let is_removed = tasks(&["/Delete", "/TN", TASK, "/F"]);
    if let Some(home) = home() {
        let program = home.join(PROGRAM);
        let end = Instant::now() + Duration::from_secs(5);
        while program.exists() && fs::remove_file(&program).is_err() {
            if Instant::now() > end {
                // Still in use, by this very program when it cleans up after Decklet.
                // SAFETY: both texts end with a zero. Without a new name, the file is deleted.
                unsafe {
                    MoveFileExW(wide(&program.to_string_lossy()).as_ptr(), null_mut(), MOVEFILE_DELAY_UNTIL_REBOOT);
                    MoveFileExW(wide(&home.to_string_lossy()).as_ptr(), null_mut(), MOVEFILE_DELAY_UNTIL_REBOOT);
                }
                break;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        let _ = fs::remove_dir(&home);
    }
    if is_removed { Ok(()) } else { Err(NO_TASK) }
}

/// Started by Windows. `decklet` tells whether it is still installed: nobody else would remove this task.
fn serve(decklet: &Path) -> Outcome {
    if !decklet.exists() {
        return clean(); // not `remove`, which would stop this very program first
    }
    // Without PawnIO, or with another processor, it still counts images.
    let mut chip = Chip::open().ok().filter(|chip| chip.temperature().is_some());
    let mut listener = None;
    let shared = View::create(MEMORY, MEMORY_RIGHTS).ok_or(NOT_READ)?;
    let questions = [create_question(ASK).ok_or(NOT_READ)?, create_question(ASK_IMAGES).ok_or(NOT_READ)?];
    shared.has_processor.store(chip.is_some().into(), Ordering::Relaxed);
    shared.version.store(VERSION, Ordering::Relaxed);
    shared.magic.store(MAGIC, Ordering::Release);

    let mut asked_at = 0;
    loop {
        // Nothing is read while nobody asks.
        let time = if listener.is_some() { LISTEN_FOR } else { INFINITE };
        let handles = [questions[0].0, questions[1].0];
        // SAFETY: both were created above, and are closed after the loop.
        match unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, time) } {
            WAIT_OBJECT_0 => {
                let temperature = chip.as_ref().and_then(Chip::temperature);
                shared.store(temperature, chip.as_mut().and_then(Chip::power), now());
            }
            IMAGES_ASKED => {
                asked_at = now();
                if listener.is_none() {
                    listener = Listener::start().ok();
                }
                let rates = listener.as_ref().map(Listener::rates).unwrap_or_default();
                shared.store_images(&rates, now());
            }
            WAIT_TIMEOUT => {}
            _ => return Err(NOT_READ),
        }
        if now() - asked_at > LISTEN_FOR.into() {
            listener = None;
        }
    }
}

const IMAGES_ASKED: u32 = WAIT_OBJECT_0 + 1;
/// Milliseconds without a question before it stops listening to the games.
const LISTEN_FOR: u32 = 10_000;

fn create_question(name: &str) -> Option<Owned> {
    let rights = Rights::new(ASK_RIGHTS)?;
    // SAFETY: the name ends with a zero, and the rights live until the end of the call.
    let question = unsafe { CreateEventW(&rights.attributes(), 0, 0, wide(name).as_ptr()) };
    (!question.is_null()).then_some(Owned(question))
}

/// `%ProgramFiles%\Decklet`. Not the variable of the environment, which a program can change.
fn home() -> Option<PathBuf> {
    known_folder(&FOLDERID_ProgramFiles).map(|folder| folder.join("Decklet"))
}

fn library() -> Option<PathBuf> {
    known_folder(&FOLDERID_ProgramFiles).map(|folder| folder.join("PawnIO").join("PawnIOLib.dll"))
}

fn known_folder(id: &GUID) -> Option<PathBuf> {
    let mut path = null_mut();
    // SAFETY: Windows allocates the text, which ends with a zero. It is freed once, after the copy.
    unsafe {
        let status = SHGetKnownFolderPath(id, 0, null_mut(), &mut path);
        let text = (status == 0 && !path.is_null()).then(|| {
            let length = (0..).take_while(|index| *path.add(*index) != 0).count();
            String::from_utf16_lossy(std::slice::from_raw_parts(path, length))
        });
        CoTaskMemFree(path.cast());
        text.map(PathBuf::from)
    }
}

fn tasks(arguments: &[&str]) -> bool {
    let Some(program) = known_folder(&FOLDERID_System).map(|folder| folder.join("schtasks.exe")) else { return false };
    Command::new(program).args(arguments).creation_flags(CREATE_NO_WINDOW).status().is_ok_and(|status| status.success())
}

fn definition_of(program: &Path, decklet: &Path) -> String {
    let escape = |path: &Path| path.to_string_lossy().replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Author>Decklet</Author>
    <Description>Lit la température et la puissance du processeur pour Decklet, avec le pilote PawnIO.</Description>
  </RegistrationInfo>
  <Triggers><BootTrigger><Enabled>true</Enabled></BootTrigger></Triggers>
  <Principals><Principal id="Author"><UserId>S-1-5-18</UserId><RunLevel>HighestAvailable</RunLevel></Principal></Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>7</Priority>
    <RestartOnFailure><Interval>PT1M</Interval><Count>3</Count></RestartOnFailure>
  </Settings>
  <Actions Context="Author"><Exec><Command>{}</Command><Arguments>{SERVE} "{}"</Arguments></Exec></Actions>
</Task>"#,
        escape(program),
        escape(decklet),
    )
}

/* ---------- The driver ---------- */

type Execute = unsafe extern "system" fn(HANDLE, *const u8, *const u64, usize, *mut u64, usize, *mut usize) -> i32;

/// The processor, through PawnIO. Never closed: the program ends with it.
struct Chip {
    driver: HANDLE,
    execute: Execute,
    /// When, and how much energy was used since the PC started.
    last: Option<(Instant, u32)>,
}

const TEMPERATURE_TARGET: u64 = 0x1a2;
const PACKAGE_TEMPERATURE: u64 = 0x1b1;
const POWER_UNIT: u64 = 0x606;
const PACKAGE_ENERGY: u64 = 0x611;

impl Chip {
    fn open() -> Outcome<Self> {
        let library = library().filter(|library| library.exists()).ok_or(NO_DRIVER)?;
        // SAFETY: a full path, in a folder where only administrators write. The names and the types are those
        // of `PawnIOLib.h`, installed next to it.
        unsafe {
            let library = LoadLibraryExW(wide(&library.to_string_lossy()).as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
            if library.is_null() {
                return Err(NO_DRIVER);
            }
            let open: unsafe extern "system" fn(*mut HANDLE) -> i32 = transmute(GetProcAddress(library, s!("pawnio_open")).ok_or(NO_DRIVER)?);
            let load: unsafe extern "system" fn(HANDLE, *const u8, usize) -> i32 = transmute(GetProcAddress(library, s!("pawnio_load")).ok_or(NO_DRIVER)?);
            let execute: Execute = transmute(GetProcAddress(library, s!("pawnio_execute")).ok_or(NO_DRIVER)?);
            let mut driver = null_mut();
            if open(&mut driver) < 0 {
                return Err(NO_DRIVER);
            }
            if load(driver, MODULE.as_ptr(), MODULE.len()) < 0 {
                return Err(NOT_READ);
            }
            Ok(Self { driver, execute, last: None })
        }
    }

    fn register(&self, number: u64) -> Option<u64> {
        let (mut value, mut count) = (0, 0);
        // SAFETY: one number in, one out, as the module asks.
        let status = unsafe { (self.execute)(self.driver, s!("ioctl_read_msr"), &number, 1, &mut value, 1, &mut count) };
        (status >= 0 && count == 1).then_some(value)
    }

    fn temperature(&self) -> Option<f32> {
        degrees(self.register(TEMPERATURE_TARGET)?, self.register(PACKAGE_TEMPERATURE)?)
    }

    /// Since the last call. None the first time.
    fn power(&mut self) -> Option<f32> {
        let (unit, energy) = (self.register(POWER_UNIT)?, self.register(PACKAGE_ENERGY)? as u32);
        let now = Instant::now();
        let (then, before) = self.last.replace((now, energy))?;
        watts(unit, before, energy, now - then)
    }
}

/// Intel says how far the processor is from its highest temperature (Software Developer's Manual, volume 4).
fn degrees(target: u64, status: u64) -> Option<f32> {
    let (highest, below) = (target >> 16 & 0xff, status >> 16 & 0x7f);
    (highest > below).then(|| (highest - below) as f32)
}

/// The counter starts again from zero, after 40 minutes at 100 W.
fn watts(unit: u64, before: u32, after: u32, time: Duration) -> Option<f32> {
    let joules = f64::from(after.wrapping_sub(before)) / f64::from(1u32 << (unit >> 8 & 0x1f));
    let is_right = (Duration::from_millis(50)..Duration::from_secs(120)).contains(&time);
    is_right.then(|| (joules / time.as_secs_f64()) as f32)
}

/* ---------- Windows ---------- */

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn now() -> u64 {
    // SAFETY: always succeeds.
    unsafe { GetTickCount64() }
}

struct Owned(HANDLE);

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: opened by this module, and closed once.
        unsafe { CloseHandle(self.0) };
    }
}

/// Who may do what, in the language of Windows (SDDL).
struct Rights(*mut c_void);

impl Rights {
    fn new(text: &str) -> Option<Self> {
        let mut descriptor = null_mut();
        // SAFETY: the text ends with a zero, and Windows allocates the result.
        let is_made = unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(wide(text).as_ptr(), 1, &mut descriptor, null_mut()) } != 0;
        is_made.then_some(Self(descriptor))
    }

    fn attributes(&self) -> SECURITY_ATTRIBUTES {
        SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: self.0, bInheritHandle: 0 }
    }
}

impl Drop for Rights {
    fn drop(&mut self) {
        // SAFETY: allocated by Windows for this value.
        unsafe { LocalFree(self.0) };
    }
}

/// The memory seen by both programs.
struct View {
    address: MEMORY_MAPPED_VIEW_ADDRESS,
    _mapping: Owned,
}

impl View {
    fn open(name: &str) -> Option<Self> {
        // SAFETY: the name ends with a zero.
        let mapping = unsafe { OpenFileMappingW(FILE_MAP_READ, 0, wide(name).as_ptr()) };
        // 0: all of it. The memory of an older program is shorter, but always a whole page.
        Self::map(mapping, FILE_MAP_READ, 0).filter(|shared| shared.magic.load(Ordering::Acquire) == MAGIC)
    }

    fn create(name: &str, rights: &str) -> Option<Self> {
        let rights = Rights::new(rights)?;
        for _ in 0..40 {
            // SAFETY: the name ends with a zero, and the rights live until the end of the call. It starts with zeros.
            let (mapping, error) = unsafe {
                let size = size_of::<Shared>() as u32;
                (CreateFileMappingW(INVALID_HANDLE_VALUE, &rights.attributes(), PAGE_READWRITE, 0, size, wide(name).as_ptr()), GetLastError())
            };
            if error != ERROR_ALREADY_EXISTS {
                return Self::map(mapping, FILE_MAP_WRITE, size_of::<Shared>());
            }
            // The one of the former program, which Decklet is looking at.
            drop(Owned(mapping));
            std::thread::sleep(Duration::from_millis(50));
        }
        None
    }

    fn map(mapping: HANDLE, how: u32, size: usize) -> Option<Self> {
        let mapping = (!mapping.is_null()).then_some(Owned(mapping))?;
        // SAFETY: Windows refuses when the memory is smaller than what is asked for.
        let address = unsafe { MapViewOfFile(mapping.0, how, 0, 0, size) };
        (!address.Value.is_null()).then_some(Self { address, _mapping: mapping })
    }
}

impl std::ops::Deref for View {
    type Target = Shared;

    fn deref(&self) -> &Shared {
        const { assert!(size_of::<Shared>() <= 4096) };
        // SAFETY: a page at least, and made of numbers that both sides read and write whole.
        // Decklet, which only reads, never calls `store`.
        unsafe { &*self.address.Value.cast() }
    }
}

impl Drop for View {
    fn drop(&mut self) {
        // SAFETY: mapped by this value, and released once.
        unsafe { UnmapViewOfFile(self.address) };
    }
}

impl Shared {
    fn store(&self, temperature: Option<f32>, power: Option<f32>, at: u64) {
        let bits = |value: Option<f32>| u64::from(value.unwrap_or(f32::NAN).to_bits());
        self.values.store(bits(temperature) | bits(power) << 32, Ordering::Relaxed);
        self.read_at.store(at, Ordering::Release);
    }

    fn store_images(&self, rates: &[Rate], at: u64) {
        self.round.fetch_add(1, Ordering::AcqRel);
        for (index, place) in self.images.iter().enumerate() {
            let rate = rates.get(index);
            place.process.store(rate.map_or(0, |rate| rate.process), Ordering::Relaxed);
            place.per_second.store(rate.map_or(f32::NAN, |rate| rate.per_second).to_bits(), Ordering::Relaxed);
            place.low.store(rate.and_then(|rate| rate.low).unwrap_or(f32::NAN).to_bits(), Ordering::Relaxed);
        }
        self.images_at.store(at, Ordering::Relaxed);
        self.round.fetch_add(1, Ordering::AcqRel);
    }

    fn images_of(&self, process: u32, now: u64) -> Option<Rate> {
        let read = |number: &AtomicU32| f32::from_bits(number.load(Ordering::Relaxed));
        for _ in 0..3 {
            let round = self.round.load(Ordering::Acquire);
            let at = self.images_at.load(Ordering::Relaxed);
            let place = self.images.iter().find(|place| place.process.load(Ordering::Relaxed) == process);
            let rate = place.map(|place| Rate { process, per_second: read(&place.per_second), low: Some(read(&place.low)).filter(|low| !low.is_nan()) });
            if round.is_multiple_of(2) && self.round.load(Ordering::Acquire) == round {
                return rate.filter(|_| at > 0 && process > 0 && now.saturating_sub(at) < TOO_OLD);
            }
            std::thread::yield_now();
        }
        None
    }

    fn latest(&self, now: u64) -> Option<(f32, f32)> {
        let read_at = self.read_at.load(Ordering::Acquire);
        let values = self.values.load(Ordering::Relaxed);
        (read_at > 0 && now.saturating_sub(read_at) < TOO_OLD).then(|| (f32::from_bits(values as u32), f32::from_bits((values >> 32) as u32)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn understands_the_registers() {
        // An i5-14600K: 100 °C at most, 58 below.
        assert_eq!(degrees(0x0064_0000, 0x883a_0000), Some(42.0));
        assert_eq!(degrees(0, 0x883a_0000), None);
        // 1 / 2^14 joule.
        let second = Duration::from_secs(1);
        assert_eq!(watts(0x000a_0e03, 1000, 1000 + 58 * 16384, second), Some(58.0));
        assert_eq!(watts(0x000a_0e03, u32::MAX - 16383, 57 * 16384, second), Some(58.0), "the counter starts again");
        assert_eq!(watts(0x000a_0e03, 0, 16384, Duration::from_secs(600)), None, "too long ago");
    }

    #[test]
    fn shares_two_numbers() {
        let name = format!(r"Local\DeckletProcessorTest{}", std::process::id());
        assert!(View::open(&name).is_none());
        let written = View::create(&name, MEMORY_RIGHTS).unwrap();
        assert!(View::open(&name).is_none(), "not ready yet");
        written.magic.store(MAGIC, Ordering::Relaxed);
        let read = View::open(&name).unwrap();
        assert_eq!(read.latest(1000), None, "nothing read yet");
        written.store(Some(42.0), Some(58.5), 1000);
        assert_eq!(read.latest(1500), Some((42.0, 58.5)));
        assert_eq!(read.latest(9000), None, "it stopped");
        written.store(Some(43.0), None, 2000);
        assert!(read.latest(2000).is_some_and(|(temperature, power)| temperature == 43.0 && power.is_nan()));

        // This test runs like Decklet, without the rights of an administrator.
        // SAFETY: the name ends with a zero. Nothing is opened when it works as wanted.
        assert!(unsafe { OpenFileMappingW(FILE_MAP_WRITE, 0, wide(&name).as_ptr()) }.is_null(), "read, never write");
        let question = create_question(&format!("{name}Ask")).unwrap();
        // SAFETY: created just above.
        let is_asked = || unsafe { WaitForSingleObject(question.0, 0) } == WAIT_OBJECT_0;
        assert!(!is_asked());
        assert!(ask(&format!("{name}Ask")) && is_asked());
        assert!(!is_asked(), "once");

        assert_eq!(read.images_of(7, 100), None);
        let rate = |process, low| Rate { process, per_second: 143.6, low };
        written.store_images(&[rate(7, Some(98.0)), rate(8, None)], 100);
        assert_eq!((read.images_of(7, 200), read.images_of(8, 200)), (Some(rate(7, Some(98.0))), Some(rate(8, None))));
        assert_eq!((read.images_of(9, 200), read.images_of(0, 200), read.images_of(7, 9000)), (None, None, None));
        written.store_images(&[], 300);
        assert_eq!(read.images_of(7, 300), None, "the game was closed");
    }

    #[test]
    fn describes_its_task() {
        let text = definition_of(Path::new(r"C:\Program Files\Decklet\x.exe"), Path::new(r"C:\Users\A & B\decklet.exe"));
        assert!(text.contains(r"<Command>C:\Program Files\Decklet\x.exe</Command>"));
        assert!(text.contains(r#"<Arguments>--cpu-sensors "C:\Users\A &amp; B\decklet.exe"</Arguments>"#));
        assert_eq!(run_job(&["decklet.exe".into(), "--hidden".into()]), None);
    }
}
