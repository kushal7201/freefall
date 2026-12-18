//! The microphone (WASAPI shared capture, 24 kHz mono PCM16) and the player
//! for the Live model's voice.
//!
//! Each works on a thread of its own: a driver can block a call for seconds,
//! and the engine must not wait for it. Opening a microphone takes Windows
//! 200 to 700 ms on a small laptop, starting one that is open about 10. So a
//! stream for the chosen microphone is kept open and stopped. Such a stream
//! records nothing, does not count as use of the microphone for Windows (its
//! privacy settings list it only after the start) and makes way for an app
//! that wants the microphone for itself.

use std::sync::mpsc::{Receiver, RecvTimeoutError, SendError, Sender, SyncSender, TryRecvError, channel, sync_channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use freefall_client_core::audio::{Converter, MicDevice, MicEvent, Microphone, Player, RATE, Recording, Sample, Voice};
use windows::Win32::Devices::FunctionDiscovery::{PKEY_Device_EnumeratorName, PKEY_Device_FriendlyName};
use windows::Win32::Foundation::{CloseHandle, E_ACCESSDENIED, E_INVALIDARG, HANDLE, PROPERTYKEY};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_E_DEVICE_IN_USE, AUDCLNT_E_DEVICE_INVALIDATED, AUDCLNT_E_INVALID_STREAM_FLAG,
    AUDCLNT_E_RESOURCES_INVALIDATED, AUDCLNT_E_SERVICE_NOT_RUNNING, AUDCLNT_E_UNSUPPORTED_FORMAT,
    AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
    AUDCLNT_STREAMFLAGS_NOPERSIST, AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, DEVICE_STATE_ACTIVE, IAudioCaptureClient,
    IAudioClient, IAudioRenderClient, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, WAVE_FORMAT_PCM,
    WAVEFORMATEX, WAVEFORMATEXTENSIBLE, eCapture, eConsole, eRender,
};
use windows::Win32::Media::KernelStreaming::WAVE_FORMAT_EXTENSIBLE;
use windows::Win32::Media::Multimedia::{KSDATAFORMAT_SUBTYPE_IEEE_FLOAT, WAVE_FORMAT_IEEE_FLOAT};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, STGM_READ,
};
use windows::Win32::System::Registry::{HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
use windows::Win32::System::Threading::{
    CreateEventW, GetCurrentThread, SetEvent, SetThreadPriority, THREAD_PRIORITY, THREAD_PRIORITY_HIGHEST,
    THREAD_PRIORITY_TIME_CRITICAL, WaitForMultipleObjects,
};
use windows::core::{Error, HRESULT, HSTRING, Result as Win};

/// What a stream holds while its thread is busy, for example with opening
/// another device: one second, in 100 ns.
const BUFFER: i64 = 10_000_000;
/// `start` waits this long for a refusal. Later ones come as `Failed`.
const START_WAIT: Duration = Duration::from_millis(60);
/// `stop` returns within this time also when the driver hangs.
const STOP_WAIT: Duration = Duration::from_millis(250);
/// How often the open stream is compared with what Windows has now.
const LOOK: Duration = Duration::from_millis(2_500);
/// An open microphone that delivers nothing at all for this long is broken.
const DEAF_AFTER: Duration = Duration::from_secs(2);
/// After a device is gone, Windows needs a moment to name the next one.
const REOPEN_FOR: Duration = Duration::from_secs(3);
/// A device that refused is asked again after this time.
const REFUSED_FOR: Duration = Duration::from_secs(30);
const NOT_FOUND: HRESULT = HRESULT(0x8007_0490_u32 as i32);
/// The audio service does not run, or the connection to it broke.
const SERVICE_NOT_ACTIVE: HRESULT = HRESULT(0x8007_0426_u32 as i32);
const RPC_UNAVAILABLE: HRESULT = HRESULT(0x8007_06BA_u32 as i32);
const RPC_FAILED: HRESULT = HRESULT(0x8007_06BE_u32 as i32);
const RPC_NO_ENDPOINT: HRESULT = HRESULT(0x8007_06D9_u32 as i32);

const NO_MICROPHONE: &str = "Windows finds no microphone. Plug one in, or turn it on in Settings > System > Sound.";
const BLOCKED: &str = "Windows does not let desktop apps use the microphone. Turn on Settings > Privacy > Microphone \
                       > Allow desktop apps to access your microphone, and the switches above it.";
const IN_USE: &str = "Another app has taken the microphone for itself. Close that app, then try again.";
const UNPLUGGED: &str =
    "The microphone was unplugged and there is no other one. Plug it in again, or choose another one in Settings.";
const NO_SERVICE: &str =
    "The Windows Audio service is not running. Restart the computer, or start Windows Audio in the Services app.";
const LATE: &str = "The microphone did not answer in time. Try again, or choose another one in Settings.";
const DEAF: &str = "The microphone is open but sends no sound. Try again, or choose another one in Settings.";
const MUTED: &str = "The microphone is muted in Windows. Turn it on in Settings > System > Sound.";
const VOLUME_0: &str = "The microphone's volume is 0 in Windows. Turn it up in Settings > System > Sound.";
const SILENT: &str = "The microphone sends only silence. Look for a mute switch on it, or a mute key on the keyboard.";

/// What went wrong and what to do, in words for the user.
fn plain(e: &Error) -> String {
    match e.code() {
        NOT_FOUND => NO_MICROPHONE.into(),
        E_ACCESSDENIED => BLOCKED.into(),
        AUDCLNT_E_DEVICE_IN_USE => IN_USE.into(),
        AUDCLNT_E_DEVICE_INVALIDATED | AUDCLNT_E_RESOURCES_INVALIDATED => UNPLUGGED.into(),
        AUDCLNT_E_SERVICE_NOT_RUNNING | SERVICE_NOT_ACTIVE | RPC_UNAVAILABLE | RPC_FAILED | RPC_NO_ENDPOINT => {
            NO_SERVICE.into()
        }
        code => format!(
            "The microphone could not be opened (Windows error {:#010X}). Try again, or choose another one in Settings.",
            code.0
        ),
    }
}

/// The protocol's format.
const OURS: WAVEFORMATEX = WAVEFORMATEX {
    wFormatTag: WAVE_FORMAT_PCM as u16,
    nChannels: 1,
    nSamplesPerSec: RATE,
    nAvgBytesPerSec: RATE * 2,
    nBlockAlign: 2,
    wBitsPerSample: 16,
    cbSize: 0,
};
const FLAGS: u32 = AUDCLNT_STREAMFLAGS_EVENTCALLBACK | AUDCLNT_STREAMFLAGS_NOPERSIST;
/// Windows converts to and from [`OURS`].
const CONVERT: u32 = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// An event that one waiting thread takes.
struct Event(HANDLE);

// SAFETY: an event handle may be used from any thread.
unsafe impl Send for Event {}
// SAFETY: as above.
unsafe impl Sync for Event {}

impl Event {
    fn new() -> Win<Event> {
        // SAFETY: a plain call; the handle is closed in `drop`.
        unsafe { CreateEventW(None, false, false, None) }.map(Event)
    }

    fn set(&self) {
        // SAFETY: the handle is open as long as `self`.
        let _ = unsafe { SetEvent(self.0) };
    }
}

impl Drop for Event {
    fn drop(&mut self) {
        // SAFETY: opened in `new`, closed once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

fn wait(events: &[&Event], ms: u32) {
    let handles: Vec<HANDLE> = events.iter().map(|e| e.0).collect();
    // SAFETY: open handles.
    unsafe { WaitForMultipleObjects(&handles, false, ms) };
}

/// A thread of this module: COM for as long as `work` runs, and ahead of the
/// programs that keep the processor busy.
fn spawn(name: &str, priority: THREAD_PRIORITY, work: impl FnOnce() + Send + 'static) -> Result<(), String> {
    let run = move || {
        // SAFETY: both change this thread only, and everything COM that
        // `work` made is gone when it returns.
        unsafe {
            let _ = SetThreadPriority(GetCurrentThread(), priority);
            let com = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
            work();
            if com {
                CoUninitialize();
            }
        }
    };
    let started = std::thread::Builder::new().name(name.into()).spawn(run);
    started.map(drop).map_err(|e| format!("audio: {e}"))
}

fn enumerator() -> Win<IMMDeviceEnumerator> {
    // SAFETY: a plain COM call on a thread with an apartment.
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}

fn id_of(device: &IMMDevice) -> Win<String> {
    // SAFETY: the string is ours to free.
    unsafe {
        let id = device.GetId()?;
        let text = id.to_string();
        CoTaskMemFree(Some(id.0 as *const _));
        Ok(text?)
    }
}

fn property(device: &IMMDevice, key: &PROPERTYKEY) -> Option<String> {
    // SAFETY: plain COM reads.
    let value = unsafe { device.OpenPropertyStore(STGM_READ).ok()?.GetValue(key).ok()? };
    Some(value.to_string()).filter(|s| !s.is_empty())
}

/// Opening a Bluetooth headset's microphone can turn its music into telephone
/// sound, so it is opened only while it is used.
fn wireless(device: &IMMDevice) -> bool {
    property(device, &PKEY_Device_EnumeratorName).is_some_and(|bus| bus.to_uppercase().starts_with("BTH"))
}

/// How a sound card stores its samples: sample, channels, rate.
type Mix = (Sample, usize, u32);

/// SAFETY: `format` comes from `GetMixFormat`.
unsafe fn read_mix(format: *const WAVEFORMATEX) -> Option<Mix> {
    // SAFETY: the caller's promise; an extensible format is longer, as its
    // tag and size say. Both are packed, so they are copied out.
    let (f, sub) = unsafe {
        let f = format.read_unaligned();
        let long = f.wFormatTag as u32 == WAVE_FORMAT_EXTENSIBLE && f.cbSize >= 22;
        let sub = long.then(|| format.cast::<WAVEFORMATEXTENSIBLE>().read_unaligned().SubFormat);
        (f, sub)
    };
    let float = match sub {
        Some(s) => s == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT,
        None => f.wFormatTag as u32 == WAVE_FORMAT_IEEE_FLOAT,
    };
    let channels = f.nChannels as usize;
    let sample = match (float, f.nBlockAlign as usize / channels.max(1)) {
        (true, 4) => Sample::F32,
        (false, 2) => Sample::I16,
        (false, 3) => Sample::I24,
        (false, 4) => Sample::I32,
        _ => return None,
    };
    Some((sample, channels, f.nSamplesPerSec))
}

/// An opened microphone, started or not.
pub(crate) struct Stream {
    id: String,
    wireless: bool,
    client: IAudioClient,
    capture: IAudioCaptureClient,
    volume: Option<IAudioEndpointVolume>,
    ready: Event,
    frame_bytes: usize,
    /// The sound card's own format, when the driver refused to have Windows
    /// convert.
    mix: Option<Mix>,
    converter: Option<Converter>,
}

impl Stream {
    /// Open `device` and leave it stopped. `own`: take its own format and
    /// convert here, without asking Windows first.
    pub(crate) fn open(device: &IMMDevice, own: bool) -> Win<Stream> {
        // SAFETY: COM calls on this thread; the format outlives its use and
        // is freed once.
        unsafe {
            let mut client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
            let mut own = own;
            if !own {
                match client.Initialize(AUDCLNT_SHAREMODE_SHARED, FLAGS | CONVERT, BUFFER, 0, &OURS, None) {
                    Err(e) if refuses_format(e.code()) => {
                        own = true;
                        // One that failed cannot be used again.
                        client = device.Activate(CLSCTX_ALL, None)?;
                    }
                    other => other?,
                }
            }
            let mut mix = None;
            if own {
                let format = client.GetMixFormat()?;
                mix = read_mix(format);
                let opened = match mix {
                    Some(_) => client.Initialize(AUDCLNT_SHAREMODE_SHARED, FLAGS, BUFFER, 0, format, None),
                    None => Err(AUDCLNT_E_UNSUPPORTED_FORMAT.into()),
                };
                CoTaskMemFree(Some(format as *const _));
                opened?;
            }
            let ready = Event::new()?;
            client.SetEventHandle(ready.0)?;
            Ok(Stream {
                id: id_of(device)?,
                wireless: wireless(device),
                capture: client.GetService()?,
                volume: device.Activate(CLSCTX_ALL, None).ok(),
                client,
                ready,
                frame_bytes: mix.map_or(2, |(sample, channels, _)| sample.bytes() * channels),
                mix,
                converter: None,
            })
        }
    }

    pub(crate) fn start(&mut self) -> Win<()> {
        self.converter = self
            .mix
            .map(|(sample, channels, rate)| Converter::new(sample, channels, rate));
        // SAFETY: a plain COM call.
        unsafe { self.client.Start() }
    }

    /// Add what was recorded since the last call, in the protocol's format.
    pub(crate) fn read(&mut self, out: &mut Vec<u8>) -> Win<()> {
        // SAFETY: the memory GetBuffer lends is read within its size and
        // given back before the next call.
        unsafe {
            while self.capture.GetNextPacketSize()? > 0 {
                let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0, 0);
                self.capture.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                if frames == 0 {
                    break;
                }
                let bytes = frames as usize * self.frame_bytes;
                // Marked silent: whatever the memory holds is not sound.
                let sound = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 == 0 && !data.is_null();
                let zeros = if sound { vec![] } else { vec![0; bytes] };
                let raw = if sound {
                    std::slice::from_raw_parts(data, bytes)
                } else {
                    &zeros
                };
                match &mut self.converter {
                    Some(c) => out.extend(c.push(raw)),
                    None => out.extend_from_slice(raw),
                }
                self.capture.ReleaseBuffer(frames)?;
            }
        }
        Ok(())
    }

    /// Close the microphone at once, then take what it recorded until now.
    /// Afterwards the stream can be started again.
    pub(crate) fn stop(&mut self, rest: &mut Vec<u8>) -> Win<()> {
        // SAFETY: plain COM calls.
        unsafe { self.client.Stop()? };
        self.read(rest)?;
        rest.extend(self.converter.as_mut().map(Converter::finish).unwrap_or_default());
        // SAFETY: as above.
        unsafe { self.client.Reset() }
    }

    /// The device is still there and the stream can be started.
    fn valid(&self) -> bool {
        // SAFETY: a plain read; it fails once the device is gone.
        unsafe { self.client.GetCurrentPadding() }.is_ok()
    }

    /// Muted, as far as Windows knows.
    fn muted(&self) -> Option<&'static str> {
        let volume = self.volume.as_ref()?;
        // SAFETY: plain reads.
        unsafe {
            if volume.GetMute().is_ok_and(|m| m.as_bool()) {
                return Some(MUTED);
            }
            let level = volume.GetMasterVolumeLevelScalar();
            level.is_ok_and(|l| l < 0.005).then_some(VOLUME_0)
        }
    }
}

fn refuses_format(code: HRESULT) -> bool {
    [
        AUDCLNT_E_UNSUPPORTED_FORMAT,
        AUDCLNT_E_INVALID_STREAM_FLAG,
        E_INVALIDARG,
    ]
    .contains(&code)
}

/// One of the three microphone switches in Windows' privacy settings is off.
/// Some versions of Windows then deliver silence instead of an error.
fn blocked() -> bool {
    const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone";
    let denied = |root: HKEY, key: &str| {
        let mut text = [0u16; 16];
        let mut bytes = size_of_val(&text) as u32;
        // SAFETY: the value is written within the size given; it is text and
        // ends with a zero.
        let read = unsafe {
            RegGetValueW(
                root,
                &HSTRING::from(key),
                &HSTRING::from("Value"),
                RRF_RT_REG_SZ,
                None,
                Some(text.as_mut_ptr().cast()),
                Some(&mut bytes),
            )
        };
        read.is_ok() && String::from_utf16_lossy(&text).starts_with("Deny")
    };
    denied(HKEY_CURRENT_USER, KEY)
        || denied(HKEY_CURRENT_USER, &format!(r"{KEY}\NonPackaged"))
        || denied(HKEY_LOCAL_MACHINE, KEY)
}

enum Order {
    Devices(Sender<Vec<MicDevice>>),
    Prepare(String),
    Start {
        device: String,
        recording: Arc<Mutex<Recording>>,
        /// Without room: `send` fails when nobody waits for the answer any more.
        answer: SyncSender<Result<(), String>>,
    },
    Stop(Sender<()>),
    Quit,
}

/// A recording that goes on.
struct Run {
    recording: Arc<Mutex<Recording>>,
    /// When sound last came.
    heard: Instant,
    /// The device is gone since then, and why.
    lost: Option<(Instant, String)>,
    /// Ask again why it is silent when there has been this much silence, ms.
    ask_at: usize,
}

/// The microphone thread.
struct Mic {
    wake: Arc<Event>,
    devices: Option<IMMDeviceEnumerator>,
    /// The device to keep open: "" is the system default. None: nobody asked.
    wanted: Option<String>,
    stream: Option<Stream>,
    run: Option<Run>,
    looked: Instant,
    /// The device that refused, and when to ask it again.
    refused: Option<(String, Instant)>,
}

impl Mic {
    fn work(mut self, orders: &Receiver<Order>) {
        loop {
            match orders.try_recv() {
                Ok(Order::Quit) | Err(TryRecvError::Disconnected) => break,
                Ok(order) => self.obey(order),
                Err(TryRecvError::Empty) if self.run.is_some() => self.record(),
                Err(TryRecvError::Empty) => {
                    wait(&[&self.wake], LOOK.as_millis() as u32);
                    if self.looked.elapsed() >= LOOK {
                        self.keep_ready();
                    }
                }
            }
        }
        self.stop();
    }

    fn obey(&mut self, order: Order) {
        match order {
            Order::Devices(answer) => drop(answer.send(self.list().unwrap_or_default())),
            Order::Prepare(device) => {
                self.wanted = Some(device);
                self.refused = None;
                if self.run.is_none() {
                    self.keep_ready();
                }
            }
            Order::Start {
                device,
                recording,
                answer,
            } => self.start(device, recording, &answer),
            Order::Stop(done) => {
                self.stop();
                let _ = done.send(());
                // Closing it can take a while, so only now.
                self.stream.take_if(|s| s.wireless);
            }
            Order::Quit => {}
        }
    }

    fn all(&mut self) -> Win<IMMDeviceEnumerator> {
        if self.devices.is_none() {
            self.devices = Some(enumerator()?);
        }
        self.devices.clone().ok_or_else(|| NOT_FOUND.into())
    }

    fn list(&mut self) -> Win<Vec<MicDevice>> {
        let all = self.all()?;
        // SAFETY: plain COM reads.
        unsafe {
            let default = all.GetDefaultAudioEndpoint(eCapture, eConsole);
            let default = default.and_then(|d| id_of(&d)).unwrap_or_default();
            let active = all.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)?;
            let mic = |i| {
                let device = active.Item(i).ok()?;
                let id = id_of(&device).ok()?;
                Some(MicDevice {
                    name: property(&device, &PKEY_Device_FriendlyName).unwrap_or_else(|| "Microphone".into()),
                    default: id == default,
                    id,
                })
            };
            Ok((0..active.GetCount()?).filter_map(mic).collect())
        }
    }

    /// The wanted device, or the system default when it is gone.
    fn find(&mut self) -> Win<(IMMDevice, String)> {
        let wanted = self.wanted.clone().unwrap_or_default();
        let all = self.all()?;
        // SAFETY: plain COM reads.
        let found = unsafe {
            let chosen = (!wanted.is_empty()).then(|| all.GetDevice(&HSTRING::from(wanted)));
            match chosen {
                Some(Ok(d)) if d.GetState().is_ok_and(|s| s == DEVICE_STATE_ACTIVE) => Ok(d),
                _ => all.GetDefaultAudioEndpoint(eCapture, eConsole),
            }
        };
        if found.as_ref().is_err_and(|e| e.code() != NOT_FOUND) {
            // The audio service was restarted: the old one is of no use.
            self.devices = None;
        }
        let device = found?;
        let id = id_of(&device)?;
        Ok((device, id))
    }

    fn open(&mut self) -> Win<Stream> {
        let (device, _) = self.find()?;
        let mut stream = Stream::open(&device, false)?;
        stream.start()?;
        Ok(stream)
    }

    /// While nobody records: have a stopped stream for the wanted device.
    fn keep_ready(&mut self) {
        self.looked = Instant::now();
        if self.wanted.is_none() {
            return;
        }
        let Ok((device, id)) = self.find() else {
            self.stream = None;
            return;
        };
        if self.stream.as_ref().is_some_and(|s| s.id == id && s.valid()) {
            return;
        }
        self.stream = None;
        let wait_longer = |(refused, again): &(String, Instant)| *refused == id && Instant::now() < *again;
        if self.refused.as_ref().is_some_and(wait_longer) || wireless(&device) {
            return;
        }
        match Stream::open(&device, false) {
            Ok(stream) => (self.stream, self.refused) = (Some(stream), None),
            // The reason is for whoever wants to record.
            Err(_) => self.refused = Some((id, Instant::now() + REFUSED_FOR)),
        }
    }

    fn start(&mut self, device: String, recording: Arc<Mutex<Recording>>, answer: &SyncSender<Result<(), String>>) {
        self.stop();
        if self.wanted.as_ref() != Some(&device) {
            self.stream = None;
            self.wanted = Some(device);
        }
        let mut ready = self.stream.take();
        let started = match &mut ready {
            Some(stream) => stream.start().is_ok(),
            None => false,
        };
        let opened = match ready {
            Some(stream) if started => Ok(stream),
            _ => self.open(),
        };
        match opened {
            Ok(stream) => {
                let _ = answer.send(Ok(()));
                if let Some(why) = stream.muted() {
                    lock(&recording).muted(why);
                }
                self.stream = Some(stream);
                self.run = Some(Run {
                    recording,
                    heard: Instant::now(),
                    lost: None,
                    ask_at: 300,
                });
                // The default may have changed a moment ago: look soon.
                self.looked = Instant::now().checked_sub(LOOK).unwrap_or_else(Instant::now);
            }
            Err(e) => {
                if let Err(SendError(Err(why))) = answer.send(Err(plain(&e))) {
                    lock(&recording).fail(&why);
                }
            }
        }
    }

    /// One turn of a recording: until sound comes, an order, or 100 ms pass.
    fn record(&mut self) {
        let (Some(run), Some(stream)) = (&mut self.run, &mut self.stream) else {
            return self.reopen();
        };
        wait(&[&self.wake, &stream.ready], 100);
        let mut pcm = Vec::new();
        let read = stream.read(&mut pcm);
        let (silent, over) = {
            let mut r = lock(&run.recording);
            r.push(&pcm);
            (r.silent_ms(), r.over())
        };
        if over {
            // Nobody listens any more: the microphone must not stay open.
            return self.stop();
        }
        if !pcm.is_empty() {
            (run.heard, run.lost) = (Instant::now(), None);
        }
        if silent >= run.ask_at {
            run.ask_at += 500;
            let why = stream.muted().or_else(|| (silent >= 2_000).then(why_silent));
            if let Some(why) = why {
                lock(&run.recording).muted(why);
            }
        }
        if let Err(e) = read {
            return self.lose(plain(&e));
        }
        if run.heard.elapsed() > DEAF_AFTER {
            return self.lose(DEAF.into());
        }
        if self.looked.elapsed() >= LOOK {
            self.follow_default();
        }
    }

    /// Another microphone became the system default (a headset was plugged
    /// in): listen there. The old one records until the new one does.
    fn follow_default(&mut self) {
        self.looked = Instant::now();
        if self.wanted.as_deref() != Some("") {
            return;
        }
        let Ok((device, id)) = self.find() else { return };
        if self.stream.as_ref().is_none_or(|s| s.id == id) {
            return;
        }
        let Ok(mut new) = Stream::open(&device, false) else {
            return;
        };
        if new.start().is_err() {
            return;
        }
        let mut rest = Vec::new();
        if let Some(mut old) = self.stream.replace(new) {
            let _ = old.stop(&mut rest);
        }
        if let Some(run) = &self.run {
            lock(&run.recording).push(&rest);
        }
    }

    /// The device is gone, or it is open and deaf.
    fn lose(&mut self, why: String) {
        self.stream = None;
        let Some(run) = &mut self.run else { return };
        if why == DEAF && run.lost.is_some() {
            // Opening it again did not help.
            lock(&run.recording).fail(DEAF);
            self.run = None;
        } else {
            let since = run.lost.take().map_or_else(Instant::now, |(since, _)| since);
            run.lost = Some((since, why));
        }
    }

    /// Go on with the device Windows names now.
    fn reopen(&mut self) {
        let opened = self.open();
        let Some(run) = &mut self.run else { return };
        let since = run.lost.as_ref().map_or_else(Instant::now, |(since, _)| *since);
        match opened {
            Ok(stream) => {
                run.heard = Instant::now();
                self.stream = Some(stream);
            }
            Err(e) if since.elapsed() > REOPEN_FOR => {
                // There was one: no microphone now means it was unplugged.
                let why = if e.code() == NOT_FOUND {
                    UNPLUGGED.into()
                } else {
                    plain(&e)
                };
                lock(&run.recording).fail(&why);
                self.run = None;
            }
            Err(_) => wait(&[&self.wake], 150),
        }
    }

    fn stop(&mut self) {
        let Some(run) = self.run.take() else { return };
        let mut rest = Vec::new();
        let broken = self.stream.as_mut().is_some_and(|s| s.stop(&mut rest).is_err());
        let silent = {
            let mut r = lock(&run.recording);
            r.push(&rest);
            r.silent_ms()
        };
        let why = (silent >= 1_000).then(|| {
            let muted = self.stream.as_ref().and_then(Stream::muted);
            muted.unwrap_or_else(why_silent)
        });
        let mut r = lock(&run.recording);
        if let Some(why) = why {
            r.muted(why);
        }
        r.finish();
        if broken {
            self.stream = None;
        }
    }
}

/// Only zeros come, and Windows does not say that it is muted.
fn why_silent() -> &'static str {
    if blocked() { BLOCKED } else { SILENT }
}

struct Worker {
    orders: Sender<Order>,
    wake: Arc<Event>,
    /// The last `stop` was not answered in time.
    closing: Option<Receiver<()>>,
}

impl Worker {
    fn spawn() -> Result<Worker, String> {
        let wake = Arc::new(Event::new().map_err(|e| format!("audio: {e}"))?);
        let (orders, rx) = channel();
        let theirs = wake.clone();
        spawn("freefall-microphone", THREAD_PRIORITY_HIGHEST, move || {
            let mic = Mic {
                wake: theirs,
                devices: None,
                wanted: None,
                stream: None,
                run: None,
                looked: Instant::now(),
                refused: None,
            };
            mic.work(&rx);
        })?;
        Ok(Worker {
            orders,
            wake,
            closing: None,
        })
    }

    fn send(&self, order: Order) -> bool {
        let sent = self.orders.send(order).is_ok();
        self.wake.set();
        sent
    }

    /// Still inside the driver since the last `stop`.
    fn stuck(&self) -> bool {
        let answer = self.closing.as_ref().map(Receiver::try_recv);
        answer == Some(Err(TryRecvError::Empty))
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.send(Order::Quit);
    }
}

/// The microphone of this computer.
#[derive(Default)]
pub struct WinMic {
    worker: Option<Worker>,
    open: Option<Arc<Mutex<Recording>>>,
}

impl WinMic {
    pub fn new() -> WinMic {
        WinMic::default()
    }

    /// Send an order to the thread; a new one when the old one hangs in a
    /// driver or is gone. The old one closes its microphone and ends by itself
    /// if the driver ever returns.
    fn order(&mut self, order: Order) -> Result<(), String> {
        if self.worker.as_ref().is_some_and(Worker::stuck) {
            self.worker = None;
        }
        let worker = match self.worker.take() {
            Some(w) => w,
            None => Worker::spawn()?,
        };
        let sent = self.worker.insert(worker).send(order);
        if sent {
            return Ok(());
        }
        self.worker = None;
        Err(LATE.into())
    }
}

impl Microphone for WinMic {
    fn devices(&mut self) -> Vec<MicDevice> {
        let (answer, reply) = channel();
        match self.order(Order::Devices(answer)) {
            Ok(()) => reply.recv_timeout(Duration::from_secs(2)).unwrap_or_default(),
            Err(_) => Vec::new(),
        }
    }

    fn prepare(&mut self, device: &str) {
        // What goes wrong is said by `start`.
        let _ = self.order(Order::Prepare(device.into()));
    }

    fn start(&mut self, device: &str, events: Sender<MicEvent>) -> Result<(), String> {
        self.stop();
        let recording = Arc::new(Mutex::new(Recording::new(events)));
        let (answer, reply) = sync_channel(0);
        self.order(Order::Start {
            device: device.into(),
            recording: recording.clone(),
            answer,
        })?;
        match reply.recv_timeout(START_WAIT) {
            Ok(Err(why)) => return Err(why),
            Err(RecvTimeoutError::Disconnected) => return Err(LATE.into()),
            Ok(Ok(())) | Err(RecvTimeoutError::Timeout) => {}
        }
        self.open = Some(recording);
        Ok(())
    }

    fn stop(&mut self) {
        let Some(recording) = self.open.take() else {
            return;
        };
        let (done, reply) = channel();
        let sent = self.worker.as_ref().is_some_and(|w| w.send(Order::Stop(done)));
        let closed = sent && reply.recv_timeout(STOP_WAIT).is_ok();
        // Also when the thread hangs: what was recorded goes out now, and
        // nothing comes after it.
        let mut r = lock(&recording);
        if !closed && !r.began() {
            r.fail(LATE);
        }
        r.finish();
        if sent
            && !closed
            && let Some(w) = &mut self.worker
        {
            w.closing = Some(reply);
        }
    }
}

impl Drop for WinMic {
    fn drop(&mut self) {
        self.stop();
    }
}

/// This much is given to Windows ahead of time, in ms. It is also how long a
/// voice still sounds after `stop`.
const AHEAD_MS: i64 = 30;
/// A little in hand before a voice starts, so a slow network is not heard.
const IN_HAND_MS: usize = 60;
/// Without anything to play, the stream and its thread go after this time.
const IDLE: Duration = Duration::from_secs(10);

#[derive(Default)]
struct Playing {
    voice: Voice,
    /// A thread takes care of it.
    thread: bool,
    /// Something is to be heard.
    sounding: bool,
}

#[derive(Default)]
struct Shared {
    playing: Mutex<Playing>,
    more: Condvar,
}

/// Plays the voice of a hosted Live model on the default loudspeaker.
#[derive(Default)]
pub struct WinPlayer {
    shared: Arc<Shared>,
}

impl WinPlayer {
    pub fn new() -> WinPlayer {
        WinPlayer::default()
    }
}

impl Player for WinPlayer {
    fn play(&mut self, pcm: &[u8]) {
        let mut p = lock(&self.shared.playing);
        p.voice.push(pcm);
        p.sounding = !p.voice.silent();
        if !p.thread && p.sounding {
            let shared = self.shared.clone();
            p.thread = spawn("freefall-voice", THREAD_PRIORITY_TIME_CRITICAL, move || speak(&shared)).is_ok();
        }
        self.shared.more.notify_one();
    }

    fn stop(&mut self) {
        let mut p = lock(&self.shared.playing);
        p.voice.clear();
        p.sounding = false;
    }

    fn playing(&self) -> bool {
        lock(&self.shared.playing).sounding
    }
}

impl Drop for WinPlayer {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The voice thread: waits for something to play, plays it, and ends after a
/// while without.
fn speak(shared: &Shared) {
    let mut speaker: Option<Speaker> = None;
    loop {
        {
            let mut p = lock(&shared.playing);
            while p.voice.silent() {
                let waited = shared
                    .more
                    .wait_timeout(p, IDLE)
                    .unwrap_or_else(PoisonError::into_inner);
                p = waited.0;
                if waited.1.timed_out() && p.voice.silent() {
                    // Under the lock: `play` then starts a new thread.
                    p.thread = false;
                    return;
                }
            }
        }
        let first = Instant::now();
        while lock(&shared.playing).voice.queued_ms() < IN_HAND_MS && first.elapsed() < Duration::from_millis(80) {
            std::thread::sleep(Duration::from_millis(10));
        }
        // A loudspeaker that was unplugged in the middle: go on with the one
        // that is the default now. None at all: there is nothing to play on.
        let played = play_out(shared, &mut speaker).or_else(|_| {
            speaker = None;
            play_out(shared, &mut speaker)
        });
        if played.is_err() {
            speaker = None;
            let mut p = lock(&shared.playing);
            p.voice = Voice::default();
            p.sounding = false;
        }
    }
}

struct Speaker {
    id: String,
    client: IAudioClient,
    render: IAudioRenderClient,
    ready: Event,
    /// Samples given to Windows ahead of time.
    ahead: u32,
}

impl Speaker {
    fn default_device() -> Win<(IMMDevice, String)> {
        // SAFETY: a plain COM read.
        let device = unsafe { enumerator()?.GetDefaultAudioEndpoint(eRender, eConsole)? };
        let id = id_of(&device)?;
        Ok((device, id))
    }

    fn open(device: &IMMDevice, id: String) -> Win<Speaker> {
        // SAFETY: plain COM calls on this thread.
        unsafe {
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, FLAGS | CONVERT, BUFFER / 5, 0, &OURS, None)?;
            let ready = Event::new()?;
            client.SetEventHandle(ready.0)?;
            let mut period = 0;
            client.GetDevicePeriod(Some(&mut period), None)?;
            // At least three turns of the sound card, in samples.
            let ahead = (period * 3).max(AHEAD_MS * 10_000) * RATE as i64 / 10_000_000;
            Ok(Speaker {
                id,
                render: client.GetService()?,
                ahead: (ahead as u32).min(client.GetBufferSize()?),
                client,
                ready,
            })
        }
    }

    /// Fill up what was played. The samples given, and what is still ahead.
    fn fill(&self, shared: &Shared) -> Win<(u32, u32)> {
        // SAFETY: the buffer has room for `free` samples of two bytes and is
        // given back at once.
        unsafe {
            let left = self.client.GetCurrentPadding()?;
            let free = self.ahead.saturating_sub(left);
            if free > 0 {
                let data = self.render.GetBuffer(free)?;
                let out = std::slice::from_raw_parts_mut(data.cast::<i16>(), free as usize);
                lock(&shared.playing).voice.fill(out);
                self.render.ReleaseBuffer(free, 0)?;
            }
            Ok((free, left))
        }
    }
}

/// Play until the voice is silent, then stop the stream: nothing runs while
/// there is nothing to play.
fn play_out(shared: &Shared, speaker: &mut Option<Speaker>) -> Win<()> {
    let (device, id) = Speaker::default_device()?;
    if speaker.as_ref().is_none_or(|s| s.id != id) {
        *speaker = Some(Speaker::open(&device, id)?);
    }
    let Some(s) = speaker else { return Ok(()) };
    s.fill(shared)?;
    // SAFETY: a plain COM call.
    unsafe { s.client.Start()? };
    // Silence that went out after the last sound.
    let mut quiet = 0;
    while quiet <= s.ahead {
        wait(&[&s.ready], 100);
        let silent = lock(&shared.playing).voice.silent();
        let (given, _) = s.fill(shared)?;
        quiet = if silent { quiet + given } else { 0 };
    }
    {
        let mut p = lock(&shared.playing);
        p.sounding = !p.voice.silent();
    }
    // SAFETY: plain COM calls.
    unsafe {
        s.client.Stop()?;
        s.client.Reset()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_refusal_says_what_to_do() {
        let says = |code: HRESULT| plain(&Error::from(code));
        assert_eq!(says(NOT_FOUND), NO_MICROPHONE);
        assert!(says(E_ACCESSDENIED).contains("Privacy > Microphone > Allow desktop apps to access your microphone"));
        assert_eq!(says(AUDCLNT_E_DEVICE_IN_USE), IN_USE);
        assert_eq!(says(AUDCLNT_E_DEVICE_INVALIDATED), UNPLUGGED);
        assert_eq!(says(AUDCLNT_E_SERVICE_NOT_RUNNING), NO_SERVICE);
        // Not active, unreachable, call failed, not registered.
        for code in [1062, 1722, 1726, 1753] {
            assert_eq!(says(HRESULT::from_win32(code)), NO_SERVICE, "{code}");
        }
        let other = says(HRESULT(0x8889_0017_u32 as i32));
        assert!(other.contains("0x88890017") && other.contains("Settings"), "{other}");
        for text in [BLOCKED, IN_USE, LATE, DEAF, MUTED, VOLUME_0, SILENT] {
            assert!(
                text.ends_with('.') && !text.contains('!') && !text.contains("  "),
                "{text}"
            );
        }
    }
}
