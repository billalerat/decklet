//! Processor, memory, disks, network and graphics card. No driver nor administrator rights needed.
//! The temperature of the processor needs both: see `processor.rs`, and `hwinfo.rs`.

use std::{
    ffi::{CStr, c_char, c_void},
    mem::{transmute, transmute_copy},
    ptr::{null, null_mut},
    sync::{Mutex, OnceLock, PoisonError},
    time::Instant,
};

use windows_sys::{
    Win32::{
        Foundation::{ERROR_SUCCESS, FARPROC, FILETIME, HMODULE},
        NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_ROW2, MIB_IF_TABLE2},
        Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives},
        System::{
            LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
            Performance::{
                PDH_FMT_COUNTERVALUE, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY, PdhAddEnglishCounterW, PdhCollectQueryData, PdhGetFormattedCounterValue,
                PdhOpenQueryW,
            },
            Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW},
            SystemInformation::{GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX},
            Threading::GetSystemTimes,
        },
    },
    core::{PCSTR, PCWSTR},
    s, w,
};

use super::{hwinfo, readings::Sensors};

const PROCESSOR: (&str, &str) = ("Processeur", "CPU");
const GRAPHICS: (&str, &str) = ("Carte graphique", "GPU");
const MEMORY: (&str, &str) = ("Mémoire", "RAM");
/// `DRIVE_FIXED`: not a USB stick, nor a disk of the network, which could be slow to answer.
const FIXED: u32 = 3;

#[derive(Default)]
pub struct Reader {
    /// Idle and total time of the processor at the last reading.
    last: Mutex<(u64, u64)>,
    /// Bytes received and sent at the last reading.
    network: Mutex<Option<(Instant, u64, u64)>>,
}

impl Reader {
    pub fn read(&self) -> Sensors {
        let processor = Processor::get();
        let mut sensors = Sensors { cpu_name: processor.name.clone(), ..Sensors::default() };
        let named = |(group, label): (&'static str, &'static str), name| (group, name, label);
        sensors.add("cpu.load", named(PROCESSOR, "Charge"), self.processor(), "%");
        sensors.add("cpu.clock", named(PROCESSOR, "Fréquence"), processor.clock(), "MHz");
        if let Some((temperature, power)) = super::processor::read() {
            sensors.add("cpu.temp", named(PROCESSOR, "Température"), Some(temperature), "°C");
            sensors.add("cpu.power", named(PROCESSOR, "Puissance"), Some(power), "W");
        }
        if let Some(status) = memory() {
            sensors.add("ram.load", named(MEMORY, "Utilisée"), Some(status.dwMemoryLoad as f32), "%");
            sensors.add("ram.used", named(MEMORY, "Utilisée (Go)"), Some((status.ullTotalPhys - status.ullAvailPhys) as f32), "B");
            sensors.add("ram.total", named(MEMORY, "Total"), Some(status.ullTotalPhys as f32), "B");
        }
        if let Some(card) = Nvidia::get() {
            card.read(&mut sensors);
        }
        for (letter, free, total) in drives() {
            let (id, name) = (letter.to_ascii_lowercase(), format!("Disque {letter}:"));
            sensors.add(&format!("disk.{id}.load"), ("Disques", &format!("{letter}: utilisé"), &name), Some(100.0 * (1.0 - free as f32 / total as f32)), "%");
            sensors.add(&format!("disk.{id}.free"), ("Disques", &format!("{letter}: libre"), &name), Some(free as f32), "B");
        }
        if let Some((down, up)) = self.network() {
            sensors.add("net.down", ("Réseau", "Réception", "Réception"), Some(down), "B/s");
            sensors.add("net.up", ("Réseau", "Envoi", "Envoi"), Some(up), "B/s");
        }
        // SAFETY: always succeeds.
        sensors.add("uptime", ("PC", "Allumé depuis", "Allumé"), Some(unsafe { GetTickCount64() } as f32 / 1000.0), "s");
        let (found, sharing) = hwinfo::read();
        sensors.add_hwinfo(found, sharing);
        sensors
    }

    /// Share of the time spent working since the last call.
    fn processor(&self) -> Option<f32> {
        let mut times = [FILETIME::default(); 3];
        let [idle, kernel, user] = &mut times;
        // SAFETY: three valid places to write to.
        if unsafe { GetSystemTimes(idle, kernel, user) } == 0 {
            return None;
        }
        let [idle, kernel, user] = times.map(|time| u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime));
        // The time of the kernel includes the idle time.
        let now = (idle, kernel + user);
        let before = std::mem::replace(&mut *self.last.lock().unwrap_or_else(PoisonError::into_inner), now);
        let (idle, total) = (now.0.saturating_sub(before.0), now.1.saturating_sub(before.1));
        (before.1 > 0 && total > 0).then(|| 100.0 * (1.0 - idle as f32 / total as f32).clamp(0.0, 1.0))
    }

    /// Bytes per second since the last call, received then sent.
    fn network(&self) -> Option<(f32, f32)> {
        let (down, up) = traffic()?;
        let now = Instant::now();
        let before = self.network.lock().unwrap_or_else(PoisonError::into_inner).replace((now, down, up));
        let (then, old_down, old_up) = before?;
        let seconds = (now - then).as_secs_f32().max(0.05);
        Some((down.saturating_sub(old_down) as f32 / seconds, up.saturating_sub(old_up) as f32 / seconds))
    }
}

/// Bytes through the real network cards. Virtual ones, such as a VPN, would count them twice.
fn traffic() -> Option<(u64, u64)> {
    const HARDWARE: u8 = 1;
    let mut table: *mut MIB_IF_TABLE2 = null_mut();
    // SAFETY: Windows allocates the table and says how many lines it has. It is freed once, after the last use.
    unsafe {
        if GetIfTable2(&mut table) != ERROR_SUCCESS || table.is_null() {
            return None;
        }
        let rows = std::slice::from_raw_parts((&raw const (*table).Table).cast::<MIB_IF_ROW2>(), (*table).NumEntries as usize);
        let real = |row: &&MIB_IF_ROW2| row.InterfaceAndOperStatusFlags._bitfield & HARDWARE != 0;
        let sum = rows.iter().filter(real).fold((0u64, 0u64), |sum, row| (sum.0.wrapping_add(row.InOctets), sum.1.wrapping_add(row.OutOctets)));
        FreeMibTable(table.cast());
        Some(sum)
    }
}

/// Letter, free and total bytes of each disk.
fn drives() -> Vec<(char, u64, u64)> {
    // SAFETY: always succeeds.
    let mask = unsafe { GetLogicalDrives() };
    let drive = |index: u8| {
        let letter = char::from(b'A' + index);
        let root: Vec<u16> = format!("{letter}:\\").encode_utf16().chain([0]).collect();
        let (mut free, mut total) = (0, 0);
        // SAFETY: the path ends with a zero, and both numbers have a place to go.
        let is_read = unsafe { GetDriveTypeW(root.as_ptr()) == FIXED && GetDiskFreeSpaceExW(root.as_ptr(), &mut free, &mut total, null_mut()) != 0 };
        (is_read && total > 0).then_some((letter, free, total))
    };
    (0..26).filter(|index| mask & (1 << index) != 0).filter_map(drive).collect()
}

fn memory() -> Option<MEMORYSTATUSEX> {
    let mut status = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    // SAFETY: the structure says its own size.
    (unsafe { GlobalMemoryStatusEx(&mut status) } != 0).then_some(status)
}

/// What does not change, and the counter of its frequency.
struct Processor {
    name: String,
    /// Megahertz at which 100 % of its performance is reached.
    base: f32,
    counter: Option<(PDH_HQUERY, PDH_HCOUNTER)>,
}

// SAFETY: these functions may be called from any thread, and the handles never change.
unsafe impl Send for Processor {}
unsafe impl Sync for Processor {}

impl Processor {
    fn get() -> &'static Self {
        static PROCESSOR: OnceLock<Processor> = OnceLock::new();
        PROCESSOR.get_or_init(|| Self {
            name: short_name(&registry_text(w!("ProcessorNameString")).unwrap_or_default()),
            base: registry_number(w!("~MHz")).unwrap_or(0) as f32,
            counter: open_counter(),
        })
    }

    /// Like the task manager: above its base frequency when it boosts.
    fn clock(&self) -> Option<f32> {
        let (query, counter) = self.counter?;
        let mut value = PDH_FMT_COUNTERVALUE::default();
        // SAFETY: both handles stay open as long as the program runs, and a number was asked for.
        let performance = unsafe {
            let is_read = PdhCollectQueryData(query) == ERROR_SUCCESS && PdhGetFormattedCounterValue(counter, PDH_FMT_DOUBLE, null_mut(), &mut value) == ERROR_SUCCESS;
            if !is_read {
                return None;
            }
            value.Anonymous.doubleValue
        };
        (self.base > 0.0 && performance > 0.0).then_some(self.base * performance as f32 / 100.0)
    }
}

fn open_counter() -> Option<(PDH_HQUERY, PDH_HCOUNTER)> {
    let (mut query, mut counter) = (null_mut(), null_mut());
    // SAFETY: both handles have a place to go. The first reading only gives a starting point.
    unsafe {
        let is_open = PdhOpenQueryW(null(), 0, &mut query) == ERROR_SUCCESS
            && PdhAddEnglishCounterW(query, w!("\\Processor Information(_Total)\\% Processor Performance"), 0, &mut counter) == ERROR_SUCCESS;
        if !is_open {
            return None;
        }
        PdhCollectQueryData(query);
    }
    Some((query, counter))
}

const DESCRIPTION: PCWSTR = w!("HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0");

fn registry_text(name: PCWSTR) -> Option<String> {
    let mut text = [0u16; 128];
    let mut size = size_of_val(&text) as u32;
    // SAFETY: the buffer is as long as said, and Windows adds the final zero.
    let status = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, DESCRIPTION, name, RRF_RT_REG_SZ, null_mut(), text.as_mut_ptr().cast(), &mut size) };
    let end = text.iter().position(|letter| *letter == 0)?;
    (status == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&text[..end]))
}

fn registry_number(name: PCWSTR) -> Option<u32> {
    let (mut number, mut size) = (0u32, 4);
    // SAFETY: four bytes, as said.
    let status = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, DESCRIPTION, name, RRF_RT_REG_DWORD, null_mut(), (&raw mut number).cast(), &mut size) };
    (status == ERROR_SUCCESS).then_some(number)
}

/// "Intel(R) Core(TM) i5-14600K CPU @ 3.50GHz" says "Core i5-14600K".
fn short_name(name: &str) -> String {
    let name = name.replace("(R)", "").replace("(TM)", "").replace("NVIDIA GeForce ", "");
    let name = name.split(" CPU").next().unwrap_or_default().split(" with ").next().unwrap_or_default();
    let words = name.split_whitespace().filter(|word| !matches!(*word, "Intel" | "AMD" | "Processor") && !word.ends_with("-Core") && !word.ends_with("th") && *word != "Gen");
    words.collect::<Vec<_>>().join(" ")
}

/// The library that comes with the driver of NVIDIA cards.
struct Nvidia {
    device: *mut c_void,
    name: String,
    utilization: Option<Pair>,
    memory: Option<Bytes>,
    temperature: Option<Chosen>,
    clock: Option<Chosen>,
    power: Option<Number>,
    fan: Option<Number>,
}

/// # Safety
/// `T` must be the type of the function found.
unsafe fn typed<T>(found: FARPROC) -> Option<T> {
    const { assert!(size_of::<T>() == size_of::<unsafe extern "system" fn() -> isize>()) };
    // SAFETY: a pointer to a function, whose type the caller knows.
    found.map(|function| unsafe { transmute_copy(&function) })
}

/// Every function returns 0 when it worked.
type Pair = unsafe extern "C" fn(*mut c_void, *mut [u32; 2]) -> i32;
type Bytes = unsafe extern "C" fn(*mut c_void, *mut [u64; 3]) -> i32;
type Chosen = unsafe extern "C" fn(*mut c_void, u32, *mut u32) -> i32;
type Number = unsafe extern "C" fn(*mut c_void, *mut u32) -> i32;
type Text = unsafe extern "C" fn(*mut c_void, *mut c_char, u32) -> i32;

// SAFETY: NVIDIA documents these functions as safe to call from any thread, and the handle never changes.
unsafe impl Send for Nvidia {}
unsafe impl Sync for Nvidia {}

impl Nvidia {
    fn get() -> Option<&'static Self> {
        static LIBRARY: OnceLock<Option<Nvidia>> = OnceLock::new();
        LIBRARY.get_or_init(Self::load).as_ref()
    }

    fn load() -> Option<Self> {
        // SAFETY: the names and types are those of `nvml.h`. The library is never unloaded.
        unsafe {
            let library: HMODULE = LoadLibraryExW(w!("nvml.dll"), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
            if library.is_null() {
                return None;
            }
            let find = |name: PCSTR| GetProcAddress(library, name);
            let start: unsafe extern "C" fn() -> i32 = transmute(find(s!("nvmlInit_v2"))?);
            let by_index: unsafe extern "C" fn(u32, *mut *mut c_void) -> i32 = transmute(find(s!("nvmlDeviceGetHandleByIndex_v2"))?);
            let mut device = null_mut();
            if start() != 0 || by_index(0, &mut device) != 0 {
                return None;
            }
            let mut name = [0; 96];
            if let Some(read) = find(s!("nvmlDeviceGetName")) {
                let read: Text = transmute(read);
                read(device, name.as_mut_ptr(), name.len() as u32 - 1);
            }
            Some(Self {
                device,
                name: short_name(&CStr::from_ptr(name.as_ptr()).to_string_lossy()),
                utilization: typed(find(s!("nvmlDeviceGetUtilizationRates"))),
                memory: typed(find(s!("nvmlDeviceGetMemoryInfo"))),
                temperature: typed(find(s!("nvmlDeviceGetTemperature"))),
                clock: typed(find(s!("nvmlDeviceGetClockInfo"))),
                power: typed(find(s!("nvmlDeviceGetPowerUsage"))),
                fan: typed(find(s!("nvmlDeviceGetFanSpeed"))),
            })
        }
    }

    fn read(&self, sensors: &mut Sensors) {
        sensors.gpu_name.clone_from(&self.name);
        let number = |ask: &dyn Fn(*mut u32) -> Option<i32>| {
            let mut value = 0;
            (ask(&mut value) == Some(0)).then_some(value as f32)
        };
        let (mut rates, mut bytes) = ([0; 2], [0; 3]);
        // SAFETY: the handle comes from the library, and every place can be written to. 0 is the sensor
        // of the chip, then its graphics clock.
        let (load, memory, temperature, clock, power, fan) = unsafe {
            (
                self.utilization.is_some_and(|ask| ask(self.device, &mut rates) == 0).then_some(rates[0] as f32),
                self.memory.is_some_and(|ask| ask(self.device, &mut bytes) == 0),
                number(&|to| self.temperature.map(|ask| ask(self.device, 0, to))),
                number(&|to| self.clock.map(|ask| ask(self.device, 0, to))),
                number(&|to| self.power.map(|ask| ask(self.device, to))),
                number(&|to| self.fan.map(|ask| ask(self.device, to))),
            )
        };
        let [total, _, used] = bytes.map(|bytes| bytes as f32);
        let named = |name| (GRAPHICS.0, name, GRAPHICS.1);
        sensors.add("gpu.load", named("Charge"), load, "%");
        sensors.add("gpu.temp", named("Température"), temperature, "°C");
        sensors.add("gpu.power", named("Puissance"), power.map(|milliwatts| milliwatts / 1000.0), "W");
        sensors.add("gpu.clock", named("Fréquence"), clock, "MHz");
        sensors.add("gpu.fan", named("Ventilateur"), fan, "%");
        if memory && total > 0.0 {
            sensors.add("vram.load", (GRAPHICS.0, "Mémoire utilisée", "VRAM"), Some(100.0 * used / total), "%");
            sensors.add("vram.used", (GRAPHICS.0, "Mémoire utilisée (Go)", "VRAM"), Some(used), "B");
            sensors.add("vram.total", (GRAPHICS.0, "Mémoire totale", "VRAM"), Some(total), "B");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_this_pc() {
        let reader = Reader::default();
        let first = reader.read();
        assert_eq!((first.value("cpu.load"), first.value("net.down")), (None, None), "nothing to compare with yet");
        std::thread::sleep(std::time::Duration::from_millis(120));
        let sensors = reader.read();
        let value = |id| sensors.value(id);
        assert!(value("cpu.load").is_some_and(|value| (0.0..=100.0).contains(&value)));
        assert!(value("cpu.clock").is_none_or(|value| (200.0..10_000.0).contains(&value)), "{:?}", value("cpu.clock"));
        assert!(value("ram.load").is_some_and(|value| value > 0.0 && value <= 100.0));
        assert!(value("ram.used") < value("ram.total"));
        assert!(value("gpu.temp").is_none_or(|value| (1.0..120.0).contains(&value)));
        assert!(value("gpu.power").is_none_or(|value| (0.0..1000.0).contains(&value)));
        assert!(value("disk.c.free").is_some() && value("uptime").is_some() && value("net.down").is_some());
        println!("{} / {}", sensors.cpu_name, sensors.gpu_name);
        for reading in &sensors.readings {
            println!("{:<34} {:<28} {}", reading.group, reading.name, reading.text());
        }
    }

    #[test]
    fn shortens_the_names_of_chips() {
        for (name, short) in [
            ("Intel(R) Core(TM) i5-14600K", "Core i5-14600K"),
            ("13th Gen Intel(R) Core(TM) i7-13700H", "Core i7-13700H"),
            ("AMD Ryzen 7 7800X3D 8-Core Processor", "Ryzen 7 7800X3D"),
            ("Intel(R) Core(TM) i7-8700K CPU @ 3.70GHz", "Core i7-8700K"),
            ("NVIDIA GeForce RTX 5070 Ti", "RTX 5070 Ti"),
        ] {
            assert_eq!(short_name(name), short);
        }
    }
}
