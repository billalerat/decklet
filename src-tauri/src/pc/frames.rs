//! Images per second of any game, from what Windows itself announces (ETW). Nothing enters the game.
//!
//! Only administrators may listen: this runs in the small program of `helper.rs`.

use std::{
    collections::{HashMap, VecDeque},
    ffi::c_void,
    ptr::null_mut,
    sync::{Arc, Mutex, PoisonError},
    thread::JoinHandle,
};

use windows_sys::{
    Win32::{
        Foundation::{ERROR_ALREADY_EXISTS, ERROR_SUCCESS},
        System::Diagnostics::Etw::{
            CONTROLTRACE_HANDLE, CloseTrace, ControlTraceW, ENABLE_TRACE_PARAMETERS, ENABLE_TRACE_PARAMETERS_VERSION_2, EVENT_CONTROL_CODE_ENABLE_PROVIDER,
            EVENT_FILTER_DESCRIPTOR, EVENT_FILTER_TYPE_EVENT_ID, EVENT_HEADER_FLAG_32_BIT_HEADER, EVENT_RECORD, EVENT_TRACE_CONTROL_STOP, EVENT_TRACE_LOGFILEW,
            EVENT_TRACE_PROPERTIES, EVENT_TRACE_REAL_TIME_MODE, EnableTraceEx2, OpenTraceW, PROCESS_TRACE_MODE_EVENT_RECORD, PROCESS_TRACE_MODE_REAL_TIME,
            PROCESSTRACE_HANDLE, ProcessTrace, StartTraceW, TRACE_LEVEL_INFORMATION, WNODE_FLAG_TRACED_GUID,
        },
    },
    core::GUID,
};

/// "Microsoft-Windows-DXGI", through which Direct3D 10, 11 and 12 show their images.
const DXGI: GUID = GUID::from_u128(0xca11c036_0102_4a2d_a6ad_f03cfed5d3c9);
/// An image is ready: `Present`, then `PresentMultiplaneOverlay`.
const PRESENTS: [u16; 2] = [42, 55];
/// `DXGI_PRESENT_TEST`: the game only asks whether its window can be seen.
const TEST: u32 = 1;
const SESSION: &str = "Decklet images";

/// Windows counts time in tenths of microseconds.
const SECOND: i64 = 10_000_000;
/// The slowest images are looked for in this much time.
const WINDOW: i64 = 30 * SECOND;
/// A game that shows nothing for this long is paused, or gone.
const SILENCE: i64 = 3 * SECOND;
/// Below, one image in a hundred means nothing.
const ENOUGH: usize = 100;
const MOST: usize = 30_000;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rate {
    pub process: u32,
    pub per_second: f32,
    /// Average rate of the slowest hundredth of the images. None at the beginning.
    pub low: Option<f32>,
}

/// The times of the last images, for each surface of each program.
#[derive(Default)]
pub struct Counter {
    surfaces: HashMap<(u32, u64), VecDeque<i64>>,
    latest: i64,
}

impl Counter {
    fn add(&mut self, process: u32, surface: u64, at: i64) {
        self.latest = self.latest.max(at);
        let times = self.surfaces.entry((process, surface)).or_default();
        times.push_back(at);
        while times.len() > MOST || times.front().is_some_and(|first| at - first > WINDOW) {
            times.pop_front();
        }
    }

    /// The busiest surface of each program that shows images now, the fastest first.
    pub fn rates(&mut self) -> Vec<Rate> {
        let latest = self.latest;
        self.surfaces.retain(|_, times| times.back().is_some_and(|last| latest - last < SILENCE));
        let mut rates: Vec<Rate> = Vec::new();
        for ((process, _), times) in &self.surfaces {
            let Some(rate) = rate(*process, times) else { continue };
            match rates.iter_mut().find(|other| other.process == *process) {
                Some(other) if other.per_second < rate.per_second => *other = rate,
                Some(_) => {}
                None => rates.push(rate),
            }
        }
        rates.sort_by(|a, b| b.per_second.total_cmp(&a.per_second));
        rates
    }
}

fn rate(process: u32, times: &VecDeque<i64>) -> Option<Rate> {
    let last = *times.back()?;
    let recent = times.iter().rev().take_while(|time| last - **time <= SECOND).count();
    let first = times[times.len() - recent];
    if last == first {
        return None;
    }
    let per_second = ((recent - 1) as f64 * SECOND as f64 / (last - first) as f64) as f32;
    let mut lengths: Vec<i64> = times.iter().zip(times.iter().skip(1)).map(|(before, after)| after - before).collect();
    let low = (lengths.len() >= ENOUGH).then(|| {
        let slowest = lengths.len().div_ceil(100);
        lengths.sort_unstable_by(|a, b| b.cmp(a));
        (slowest as f64 * SECOND as f64 / lengths[..slowest].iter().sum::<i64>().max(1) as f64) as f32
    });
    Some(Rate { process, per_second, low })
}

/// Listens until it is dropped.
pub struct Listener {
    counter: Arc<Mutex<Counter>>,
    session: CONTROLTRACE_HANDLE,
    reading: PROCESSTRACE_HANDLE,
    thread: Option<JoinHandle<()>>,
}

impl Listener {
    /// The error of Windows when it refuses.
    pub fn start() -> Result<Self, u32> {
        let session = open_session()?;
        let counter = Arc::new(Mutex::new(Counter::default()));
        let mut name = wide(SESSION);
        let mut source = EVENT_TRACE_LOGFILEW { LoggerName: name.as_mut_ptr(), ..Default::default() };
        source.Anonymous1.ProcessTraceMode = PROCESS_TRACE_MODE_REAL_TIME | PROCESS_TRACE_MODE_EVENT_RECORD;
        match read(source, &counter) {
            Ok((reading, thread)) => Ok(Self { counter, session, reading, thread: Some(thread) }),
            Err(error) => {
                close_session(session);
                Err(error)
            }
        }
    }

    pub fn rates(&self) -> Vec<Rate> {
        self.counter.lock().unwrap_or_else(PoisonError::into_inner).rates()
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        close_session(self.session);
        // SAFETY: opened by `read`, and closed once. The thread ends by itself.
        unsafe { CloseTrace(self.reading) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Windows writes the name of the session after the properties.
#[repr(C)]
struct Properties {
    head: EVENT_TRACE_PROPERTIES,
    name: [u16; 260],
}

fn properties() -> Properties {
    let mut head = EVENT_TRACE_PROPERTIES::default();
    head.Wnode.BufferSize = size_of::<Properties>() as u32;
    head.Wnode.Flags = WNODE_FLAG_TRACED_GUID;
    head.Wnode.ClientContext = 1; // the precise clock
    head.LogFileMode = EVENT_TRACE_REAL_TIME_MODE;
    head.BufferSize = 16;
    head.FlushTimer = 1;
    head.LoggerNameOffset = std::mem::offset_of!(Properties, name) as u32;
    Properties { head, name: [0; 260] }
}

fn open_session() -> Result<CONTROLTRACE_HANDLE, u32> {
    let name = wide(SESSION);
    let mut session = CONTROLTRACE_HANDLE::default();
    let mut start = || {
        let mut properties = properties();
        // SAFETY: the name ends with a zero, and the properties say their own size.
        unsafe { StartTraceW(&mut session, name.as_ptr(), &mut properties.head) }
    };
    let mut status = start();
    if status == ERROR_ALREADY_EXISTS {
        // Left by a program that was stopped.
        let mut properties = properties();
        // SAFETY: as above.
        unsafe { ControlTraceW(CONTROLTRACE_HANDLE::default(), name.as_ptr(), &mut properties.head, EVENT_TRACE_CONTROL_STOP) };
        status = start();
    }
    if status != ERROR_SUCCESS {
        return Err(status);
    }
    let status = listen_to_presents(session);
    if status != ERROR_SUCCESS {
        close_session(session);
        return Err(status);
    }
    Ok(session)
}

/// Only the two events that matter: the others would cost for nothing.
fn listen_to_presents(session: CONTROLTRACE_HANDLE) -> u32 {
    /// `EVENT_FILTER_EVENT_ID`, with its two numbers.
    #[repr(C)]
    struct Filter {
        is_in: bool,
        reserved: u8,
        count: u16,
        events: [u16; PRESENTS.len()],
    }
    let filter = Filter { is_in: true, reserved: 0, count: PRESENTS.len() as u16, events: PRESENTS };
    let mut filters = EVENT_FILTER_DESCRIPTOR { Ptr: (&raw const filter) as u64, Size: size_of::<Filter>() as u32, Type: EVENT_FILTER_TYPE_EVENT_ID };
    let parameters = ENABLE_TRACE_PARAMETERS { Version: ENABLE_TRACE_PARAMETERS_VERSION_2, EnableFilterDesc: &mut filters, FilterDescCount: 1, ..Default::default() };
    // SAFETY: everything pointed to lives until the end of the call.
    unsafe { EnableTraceEx2(session, &DXGI, EVENT_CONTROL_CODE_ENABLE_PROVIDER, TRACE_LEVEL_INFORMATION as u8, 0, 0, 0, &parameters) }
}

fn close_session(session: CONTROLTRACE_HANDLE) {
    let mut properties = properties();
    // SAFETY: the handle is the one of `StartTraceW`.
    unsafe { ControlTraceW(session, null_mut(), &mut properties.head, EVENT_TRACE_CONTROL_STOP) };
}

/// Fills the counter from a thread, until the source ends.
fn read(mut source: EVENT_TRACE_LOGFILEW, counter: &Arc<Mutex<Counter>>) -> Result<(PROCESSTRACE_HANDLE, JoinHandle<()>), u32> {
    // Given back when the thread ends.
    let context = Arc::into_raw(Arc::clone(counter));
    source.Context = context.cast_mut().cast();
    source.Anonymous2.EventRecordCallback = Some(receive);
    // SAFETY: the texts of `source` live until the end of the call, which copies them.
    let reading = unsafe { OpenTraceW(&mut source) };
    if reading.Value == u64::MAX {
        // SAFETY: nothing else uses it.
        drop(unsafe { Arc::from_raw(context) });
        return Err(std::io::Error::last_os_error().raw_os_error().unwrap_or_default() as u32);
    }
    let context = context as usize;
    let thread = std::thread::spawn(move || {
        // SAFETY: the handle was opened above. `receive` is never called after the end of `ProcessTrace`, so that
        // the counter can be given back.
        unsafe {
            ProcessTrace(&reading, 1, null_mut(), null_mut());
            drop(Arc::from_raw(context as *const Mutex<Counter>));
        }
    });
    Ok((reading, thread))
}

/// Called by Windows for each event.
unsafe extern "system" fn receive(record: *mut EVENT_RECORD) {
    // SAFETY: Windows gives a whole record, and the context is the counter of `read`.
    let (record, counter) = unsafe { (&*record, &*(*record).UserContext.cast::<Mutex<Counter>>()) };
    let header = &record.EventHeader;
    if !PRESENTS.contains(&header.EventDescriptor.Id) || !is_same(&header.ProviderId, &DXGI) {
        return;
    }
    let is_short = u32::from(header.Flags) & EVENT_HEADER_FLAG_32_BIT_HEADER != 0;
    // SAFETY: Windows says how long the data is.
    let data = unsafe { bytes(record.UserData, record.UserDataLength.into()) };
    if let Some((surface, flags)) = read_present(data, is_short)
        && flags & TEST == 0
    {
        counter.lock().unwrap_or_else(PoisonError::into_inner).add(header.ProcessId, surface, header.TimeStamp);
    }
}

unsafe fn bytes<'a>(data: *const c_void, length: usize) -> &'a [u8] {
    if data.is_null() { &[] } else { unsafe { std::slice::from_raw_parts(data.cast(), length) } }
}

/// The address of the surface, as long as those of the program, then the flags.
fn read_present(data: &[u8], is_short: bool) -> Option<(u64, u32)> {
    let (surface, rest) = if is_short {
        let (surface, rest) = data.split_first_chunk::<4>()?;
        (u32::from_le_bytes(*surface).into(), rest)
    } else {
        let (surface, rest) = data.split_first_chunk::<8>()?;
        (u64::from_le_bytes(*surface), rest)
    };
    Some((surface, u32::from_le_bytes(*rest.first_chunk::<4>()?)))
}

fn is_same(a: &GUID, b: &GUID) -> bool {
    (a.data1, a.data2, a.data3, a.data4) == (b.data1, b.data2, b.data3, b.data4)
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

#[cfg(test)]
mod tests {
    use windows_sys::Win32::{
        Foundation::ERROR_ACCESS_DENIED,
        System::Diagnostics::Etw::{
            EVENT_DATA_DESCRIPTOR, EVENT_DESCRIPTOR, EVENT_TRACE_FILE_MODE_SEQUENTIAL, EVENT_TRACE_PRIVATE_IN_PROC, EVENT_TRACE_PRIVATE_LOGGER_MODE, EventRegister,
            EventUnregister, EventWrite,
        },
    };

    use super::*;

    #[test]
    fn counts_images_and_the_slowest_ones() {
        let mut counter = Counter::default();
        assert!(counter.rates().is_empty());
        // 100 images per second, and one in fifty that takes five times longer.
        let mut at = 0;
        for image in 0..2000 {
            at += if image % 50 == 0 { SECOND / 20 } else { SECOND / 100 };
            counter.add(7, 1, at);
            if image % 10 == 0 {
                counter.add(7, 2, at); // a slower surface of the same game
            }
            if image % 4 == 0 {
                counter.add(8, 1, at);
            }
        }
        let rates = counter.rates();
        assert_eq!(rates.iter().map(|rate| rate.process).collect::<Vec<_>>(), [7, 8]);
        assert!((90.0..100.0).contains(&rates[0].per_second), "{rates:?}");
        assert_eq!(rates[0].low.map(f32::round), Some(20.0));

        // The first game stops: after a moment, only the other one counts.
        for image in 0..200 {
            counter.add(8, 1, at + image * SECOND / 50);
        }
        assert_eq!(counter.rates().iter().map(|rate| (rate.process, rate.per_second.round())).collect::<Vec<_>>(), [(8, 50.0)]);

        let mut start = Counter::default();
        (0..50).for_each(|image| start.add(9, 1, image * SECOND / 60));
        assert_eq!(start.rates()[0].low, None, "too early to say");
    }

    #[test]
    fn understands_both_sizes_of_programs() {
        let long = [&0x1234_5678_9abc_u64.to_le_bytes()[..], &1u32.to_le_bytes(), &0u32.to_le_bytes()].concat();
        assert_eq!(read_present(&long, false), Some((0x1234_5678_9abc, 1)));
        let short = [&0x1234_5678_u32.to_le_bytes()[..], &0u32.to_le_bytes()].concat();
        assert_eq!(read_present(&short, true), Some((0x1234_5678, 0)));
        assert_eq!(read_present(&long[..9], false), None);
    }

    /// This test has no administrator rights: Windows must refuse for this reason, not for a wrong request.
    #[test]
    fn asks_windows_the_right_way() {
        let refused = Listener::start().err();
        assert!(matches!(refused, None | Some(ERROR_ACCESS_DENIED)), "{refused:?}");
    }

    /// Any program may record its own events in a file: enough to test all the reading, with real events.
    #[test]
    fn reads_real_events() {
        let folder = tempfile::tempdir().unwrap();
        let path = wide(&folder.path().join("images.etl").to_string_lossy());
        #[repr(C)]
        struct WithFile {
            head: EVENT_TRACE_PROPERTIES,
            name: [u16; 260],
            file: [u16; 260],
        }
        let mut request = WithFile { head: properties().head, name: [0; 260], file: [0; 260] };
        request.file[..path.len()].copy_from_slice(&path);
        request.head.Wnode.BufferSize = size_of::<WithFile>() as u32;
        request.head.Wnode.Guid = DXGI;
        request.head.LogFileMode = EVENT_TRACE_FILE_MODE_SEQUENTIAL | EVENT_TRACE_PRIVATE_LOGGER_MODE | EVENT_TRACE_PRIVATE_IN_PROC;
        request.head.LogFileNameOffset = std::mem::offset_of!(WithFile, file) as u32;

        // SAFETY: every text ends with a zero and every address lives until the end of its call.
        unsafe {
            let mut provider = Default::default();
            assert_eq!(EventRegister(&DXGI, None, null_mut(), &mut provider), ERROR_SUCCESS);
            let mut session = CONTROLTRACE_HANDLE::default();
            assert_eq!(StartTraceW(&mut session, wide("Decklet test").as_ptr(), &mut request.head), ERROR_SUCCESS);
            assert_eq!(EnableTraceEx2(session, &DXGI, EVENT_CONTROL_CODE_ENABLE_PROVIDER, TRACE_LEVEL_INFORMATION as u8, 0, 0, 0, std::ptr::null()), ERROR_SUCCESS);
            for image in 0..60u32 {
                let (surface, flags) = (0xabcd_u64, u32::from(image % 6 == 0) * TEST);
                let field = |address: *const c_void, size| EVENT_DATA_DESCRIPTOR { Ptr: address as u64, Size: size, ..Default::default() };
                let fields = [field((&raw const surface).cast(), 8), field((&raw const flags).cast(), 4), field((&raw const flags).cast(), 4)];
                // One event in three is not an image.
                let id = if image % 3 == 2 { 43 } else { PRESENTS[(image % 3) as usize] };
                let event = EVENT_DESCRIPTOR { Id: id, Level: TRACE_LEVEL_INFORMATION as u8, ..Default::default() };
                assert_eq!(EventWrite(provider, &event, 3, fields.as_ptr()), ERROR_SUCCESS);
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            close_session(session);
            EventUnregister(provider);
        }

        let counter = Arc::new(Mutex::new(Counter::default()));
        let file = folder.path().read_dir().unwrap().next().expect("a recording").unwrap().path();
        let mut name = wide(&file.to_string_lossy());
        let mut source = EVENT_TRACE_LOGFILEW { LogFileName: name.as_mut_ptr(), ..Default::default() };
        source.Anonymous1.ProcessTraceMode = PROCESS_TRACE_MODE_EVENT_RECORD;
        let (reading, thread) = read(source, &counter).unwrap();
        thread.join().unwrap();
        // SAFETY: opened just above.
        unsafe { CloseTrace(reading) };
        let mut counter = counter.lock().unwrap();
        let times = &counter.surfaces[&(std::process::id(), 0xabcd)];
        assert_eq!(times.len(), 30, "two in three, without the tests");
        assert!(times.iter().zip(times.iter().skip(1)).all(|(before, after)| after > before));
        assert!((20.0..500.0).contains(&counter.rates()[0].per_second));
    }
}
