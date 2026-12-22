//! Processor, memory and graphics card. No driver nor administrator rights needed.

use std::{
    ffi::c_void,
    mem::transmute,
    sync::{Mutex, OnceLock, PoisonError},
};

use windows_sys::{
    Win32::{
        Foundation::{FILETIME, HMODULE},
        System::{
            LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
            SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
            Threading::GetSystemTimes,
        },
    },
    core::PCSTR,
    s, w,
};

use super::Sensors;

#[derive(Default)]
pub struct Reader {
    /// Idle and total time of the processor at the last reading.
    last: Mutex<(u64, u64)>,
}

impl Reader {
    pub fn read(&self) -> Sensors {
        let (gpu, gpu_temperature) = Nvidia::get().map_or((None, None), Nvidia::read);
        Sensors { cpu: self.processor(), memory: memory(), gpu, gpu_temperature }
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
}

fn memory() -> Option<f32> {
    let mut status = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    // SAFETY: the structure says its own size.
    (unsafe { GlobalMemoryStatusEx(&mut status) } != 0).then_some(status.dwMemoryLoad as f32)
}

/// The library that comes with the driver of NVIDIA cards.
struct Nvidia {
    device: *mut c_void,
    utilization: Utilization,
    temperature: Temperature,
}

type Utilization = unsafe extern "C" fn(*mut c_void, *mut [u32; 2]) -> i32;
type Temperature = unsafe extern "C" fn(*mut c_void, u32, *mut u32) -> i32;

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
            let library: HMODULE = LoadLibraryExW(w!("nvml.dll"), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
            if library.is_null() {
                return None;
            }
            let find = |name: PCSTR| GetProcAddress(library, name);
            let start: unsafe extern "C" fn() -> i32 = transmute(find(s!("nvmlInit_v2"))?);
            let by_index: unsafe extern "C" fn(u32, *mut *mut c_void) -> i32 = transmute(find(s!("nvmlDeviceGetHandleByIndex_v2"))?);
            let mut device = std::ptr::null_mut();
            if start() != 0 || by_index(0, &mut device) != 0 {
                return None;
            }
            let utilization: Utilization = transmute(find(s!("nvmlDeviceGetUtilizationRates"))?);
            let temperature: Temperature = transmute(find(s!("nvmlDeviceGetTemperature"))?);
            Some(Self { device, utilization, temperature })
        }
    }

    fn read(&self) -> (Option<f32>, Option<f32>) {
        let (mut rates, mut degrees) = ([0; 2], 0);
        // SAFETY: the handle comes from the library, and both places can be written to. 0 is the sensor of the chip.
        unsafe {
            let is_used = (self.utilization)(self.device, &mut rates) == 0;
            let is_warm = (self.temperature)(self.device, 0, &mut degrees) == 0;
            (is_used.then_some(rates[0] as f32), is_warm.then_some(degrees as f32))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_this_pc() {
        let reader = Reader::default();
        assert_eq!(reader.read().cpu, None, "nothing to compare with yet");
        std::thread::sleep(std::time::Duration::from_millis(120));
        let sensors = reader.read();
        assert!(sensors.cpu.is_some_and(|value| (0.0..=100.0).contains(&value)));
        assert!(sensors.memory.is_some_and(|value| value > 0.0 && value <= 100.0));
        assert!(sensors.gpu_temperature.is_none_or(|value| (1.0..120.0).contains(&value)));
    }
}
