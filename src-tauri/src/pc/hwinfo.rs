//! Sensors shared by HWiNFO, in the two ways its manual describes: the memory it shares ("Shared Memory
//! Support", everything, 12 hours in the free version), or the registry ("HWiNFO Gadget", chosen sensors).

use std::{
    ptr::{null, null_mut},
    slice,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use windows_sys::Win32::{
    Foundation::{CloseHandle, ERROR_SUCCESS, FILETIME, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0},
    System::{
        Memory::{FILE_MAP_READ, MEMORY_BASIC_INFORMATION, MapViewOfFile, OpenFileMappingW, UnmapViewOfFile, VirtualQuery},
        Registry::{HKEY, HKEY_CURRENT_USER, KEY_READ, REG_SZ, RegCloseKey, RegEnumValueW, RegOpenKeyExW, RegQueryInfoKeyW},
        Threading::{OpenMutexW, ReleaseMutex, SYNCHRONIZATION_SYNCHRONIZE, WaitForSingleObject},
    },
};

use super::readings::{Measure, Sharing};

const MEMORY: &str = r"Global\HWiNFO_SENS_SM2";
const MUTEX: &str = r"Global\HWiNFO_SM2_MUTEX";
const GADGET: &str = r"Software\HWiNFO64\VSB";
/// HWiNFO writes every two seconds by default. Older values are those of a program that was closed.
const TOO_OLD: Duration = Duration::from_secs(30);
const MOST: usize = 5000;

pub fn read() -> (Vec<Measure>, Sharing) {
    if let Some(found) = read_memory(MEMORY).and_then(|bytes| parse(&bytes, now())).filter(|found| !found.is_empty()) {
        return (found, Sharing::All);
    }
    (read_gadget().unwrap_or_default(), Sharing::Some)
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs() as i64)
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

struct Owned(HANDLE);

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: opened by this module, and closed once.
        unsafe { CloseHandle(self.0) };
    }
}

/// A copy of the memory. Nothing stays open: HWiNFO could not share again after a pause.
fn read_memory(name: &str) -> Option<Vec<u8>> {
    // SAFETY: the names end with a zero. The view is read within the size Windows gives, then released.
    unsafe {
        let mapping = OpenFileMappingW(FILE_MAP_READ, 0, wide(name).as_ptr());
        let mapping = (!mapping.is_null()).then_some(Owned(mapping))?;
        let mutex = OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, 0, wide(MUTEX).as_ptr());
        let mutex = (!mutex.is_null()).then_some(Owned(mutex));
        let is_mine = mutex.as_ref().is_some_and(|mutex| matches!(WaitForSingleObject(mutex.0, 100), WAIT_OBJECT_0 | WAIT_ABANDONED));

        let view = MapViewOfFile(mapping.0, FILE_MAP_READ, 0, 0, 0);
        let mut copy = None;
        if !view.Value.is_null() {
            let mut region = MEMORY_BASIC_INFORMATION::default();
            if VirtualQuery(view.Value, &mut region, size_of::<MEMORY_BASIC_INFORMATION>()) > 0 {
                copy = Some(slice::from_raw_parts(view.Value.cast::<u8>(), region.RegionSize).to_vec());
            }
            UnmapViewOfFile(view);
        }
        if let (true, Some(mutex)) = (is_mine, &mutex) {
            ReleaseMutex(mutex.0);
        }
        copy
    }
}

fn number(bytes: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?) as usize)
}

/// A table of the memory: where it starts, how long a line is, how many there are.
fn lines(bytes: &[u8], at: usize, shortest: usize) -> Option<Vec<&[u8]>> {
    let (start, length, count) = (number(bytes, at)?, number(bytes, at + 4)?, number(bytes, at + 8)?);
    if length < shortest || count > MOST {
        return None;
    }
    (0..count).map(|index| bytes.get(start.checked_add(index * length)?..)?.get(..length)).collect()
}

/// Up to the first zero. Windows-1252 where it is not UTF-8.
fn text(bytes: &[u8]) -> String {
    let bytes = bytes.split(|byte| *byte == 0).next().unwrap_or_default();
    std::str::from_utf8(bytes).map_or_else(|_| bytes.iter().map(|byte| char::from(*byte)).collect(), str::to_owned).trim().to_owned()
}

/// Sizes and places come from the header: newer versions only add fields at the end of each line.
fn parse(bytes: &[u8], now: i64) -> Option<Vec<Measure>> {
    if bytes.get(..4)? != b"HWiS" {
        return None; // no longer shared
    }
    let written = i64::from_le_bytes(bytes.get(12..20)?.try_into().ok()?);
    if now.saturating_sub(written) > TOO_OLD.as_secs() as i64 {
        return None;
    }
    // The name of the user, in UTF-8 when there is one.
    let name = |line: &[u8], old: usize, new: usize| {
        let new = line.get(new..new + 128).map(text).unwrap_or_default();
        if new.is_empty() { text(&line[old..old + 128]) } else { new }
    };
    let sensors: Vec<String> = lines(bytes, 20, 264)?.into_iter().map(|line| name(line, 136, 264)).collect();
    let measure = |line: &[u8]| {
        let sensor = sensors.get(number(line, 4)?)?.clone();
        let value = f64::from_le_bytes(line[284..292].try_into().ok()?) as f32;
        let unit = line.get(444..460).map(text).filter(|unit| !unit.is_empty()).unwrap_or_else(|| text(&line[268..284]));
        // Type 0: an empty line.
        (number(line, 0)? != 0 && value.is_finite()).then(|| Measure { sensor, label: name(line, 140, 316), original: text(&line[12..140]), value, unit })
    };
    Some(lines(bytes, 32, 316)?.into_iter().filter_map(measure).collect())
}

/// `Sensor0`, `Label0`, `Value0` ("57 °C") and `ValueRaw0` ("57") for each ticked sensor.
fn read_gadget() -> Option<Vec<Measure>> {
    struct Key(HKEY);
    impl Drop for Key {
        fn drop(&mut self) {
            // SAFETY: opened below, and closed once.
            unsafe { RegCloseKey(self.0) };
        }
    }

    let mut key = null_mut();
    // SAFETY: the name ends with a zero, and the handle has a place to go.
    if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, wide(GADGET).as_ptr(), 0, KEY_READ, &mut key) } != ERROR_SUCCESS {
        return None;
    }
    let key = Key(key);
    let mut written = FILETIME::default();
    // SAFETY: everything that is not wanted is null, as documented.
    let status = unsafe {
        RegQueryInfoKeyW(key.0, null_mut(), null_mut(), null(), null_mut(), null_mut(), null_mut(), null_mut(), null_mut(), null_mut(), null_mut(), &mut written)
    };
    if status != ERROR_SUCCESS || age(written) > TOO_OLD {
        return None;
    }

    let mut values = Vec::new();
    for index in 0..(MOST as u32) {
        let (mut name, mut data) = ([0u16; 64], [0u16; 512]);
        let (mut name_length, mut size, mut kind) = (name.len() as u32, size_of_val(&data) as u32, 0);
        // SAFETY: both places are as long as said. What does not fit is refused, not cut.
        let status = unsafe {
            RegEnumValueW(key.0, index, name.as_mut_ptr(), &mut name_length, null(), &mut kind, data.as_mut_ptr().cast(), &mut size)
        };
        if status != ERROR_SUCCESS {
            break;
        }
        if kind == REG_SZ {
            let data = &data[..size as usize / 2];
            let end = data.iter().position(|letter| *letter == 0).unwrap_or(data.len());
            values.push((String::from_utf16_lossy(&name[..name_length as usize]), String::from_utf16_lossy(&data[..end])));
        }
    }
    Some(gather(&values))
}

fn age(written: FILETIME) -> Duration {
    /// Between 1601 and 1970, in tenths of microseconds.
    const EPOCH: u64 = 116_444_736_000_000_000;
    let ticks = u64::from(written.dwHighDateTime) << 32 | u64::from(written.dwLowDateTime);
    let time = UNIX_EPOCH + Duration::from_nanos(ticks.saturating_sub(EPOCH).saturating_mul(100));
    SystemTime::now().duration_since(time).unwrap_or_default()
}

fn gather(values: &[(String, String)]) -> Vec<Measure> {
    let get = |name: &str, index: usize| values.iter().find(|(other, _)| *other == format!("{name}{index}")).map(|(_, value)| value.as_str());
    let mut indexes: Vec<usize> = values.iter().filter_map(|(name, _)| name.strip_prefix("Label")?.parse().ok()).collect();
    indexes.sort_unstable();
    let measure = |index| {
        let shown = get("Value", index)?;
        let end = shown.find(|letter: char| !letter.is_ascii_digit() && !matches!(letter, '.' | ',' | '-' | ' ')).unwrap_or(shown.len());
        let value = get("ValueRaw", index).unwrap_or(&shown[..end]).trim().replace(',', ".").parse().ok()?;
        Some(Measure { sensor: get("Sensor", index)?.into(), label: get("Label", index)?.into(), original: String::new(), value, unit: shown[end..].trim().into() })
    };
    indexes.into_iter().filter_map(measure).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The memory of HWiNFO, with `extra` more bytes at the end of each line.
    fn memory(written: i64, sensor_extra: usize, line_extra: usize) -> Vec<u8> {
        let put = |line: &mut Vec<u8>, at: usize, data: &[u8]| line[at..at + data.len()].copy_from_slice(data);
        let mut sensor = vec![0; 264 + sensor_extra];
        put(&mut sensor, 8, b"CPU [#0]");
        put(&mut sensor, 136, b"CPU [#0]: Mon processeur");
        let line = |kind: u32, label: &[u8], unit: &[u8], value: f64| {
            let mut line = vec![0; 316 + line_extra];
            put(&mut line, 0, &kind.to_le_bytes());
            put(&mut line, 12, b"Original");
            put(&mut line, 140, label);
            put(&mut line, 268, unit);
            put(&mut line, 284, &value.to_le_bytes());
            if line_extra > 0 {
                put(&mut line, 316, "Température".as_bytes());
                put(&mut line, 444, "°C".as_bytes());
            }
            line
        };
        let lines = [line(1, b"Temp\xe9rature", b"\xb0C", 57.0), line(0, b"", b"", 0.0)];
        let mut bytes = b"HWiS".to_vec();
        for value in [2u32, 0] {
            bytes.extend(value.to_le_bytes());
        }
        bytes.extend(written.to_le_bytes());
        for value in [44, sensor.len(), 1, 44 + sensor.len(), lines[0].len(), lines.len()] {
            bytes.extend((value as u32).to_le_bytes());
        }
        [bytes, sensor, lines.concat()].concat()
    }

    #[test]
    fn reads_the_shared_memory() {
        let wanted = Measure { sensor: "CPU [#0]: Mon processeur".into(), label: "Température".into(), original: "Original".into(), value: 57.0, unit: "°C".into() };
        assert_eq!(parse(&memory(100, 0, 0), 101), Some(vec![wanted.clone()]), "first version");
        assert_eq!(parse(&memory(100, 128, 144), 101), Some(vec![wanted]), "with UTF-8 names");
        assert_eq!(parse(&memory(100, 0, 0), 200), None, "HWiNFO was closed");
        let whole = memory(100, 0, 0);
        assert_eq!(parse(&[b"DEAD", &whole[4..]].concat(), 101), None, "no longer shared");
        for length in 0..whole.len() {
            parse(&whole[..length], 101); // never out of bounds
        }
        let mut wrong = whole.clone();
        wrong[32..36].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(parse(&wrong, 101), None);
        assert!(read_memory(r"Local\decklet-nothing").is_none());
    }

    #[test]
    fn reads_the_gadget() {
        let values = [
            ("Sensor0", "CPU [#0]: X"), ("Label0", "CPU Package"), ("Value0", "57 °C"), ("ValueRaw0", "57"), ("Color0", "00ff00"),
            ("Sensor10", "Carte mère"), ("Label10", "Tension"), ("Value10", "1,234 V"),
            ("Label11", "sans valeur"),
        ]
        .map(|(name, value)| (name.to_owned(), value.to_owned()));
        let found: Vec<_> = gather(&values).into_iter().map(|measure| (measure.label, measure.value, measure.unit)).collect();
        assert_eq!(found, [("CPU Package".into(), 57.0, "°C".into()), ("Tension".into(), 1.234, "V".into())]);
    }
}
