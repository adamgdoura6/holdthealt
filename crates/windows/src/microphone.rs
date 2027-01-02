//! Records the microphone as 16 kHz mono. Windows does the conversion from whatever the device delivers.
use std::{
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use holdthealt_core::engine::SAMPLE_RATE;
use windows::{
    Win32::{
        Devices::FunctionDiscovery::PKEY_Device_FriendlyName,
        Foundation::{CloseHandle, HANDLE},
        Media::Audio::*,
        System::{
            Com::{StructuredStorage::PropVariantToStringAlloc, *},
            Threading::{CreateEventW, WaitForSingleObject},
        },
    },
    core::{HSTRING, PWSTR, Result},
};

/// People often let go of the shortcut on their last syllable.
const TAIL: Duration = Duration::from_millis(120);
/// A recording takes in nothing after this.
pub const LONGEST: Duration = Duration::from_secs(600);

pub struct Device {
    pub id: String,
    pub name: String,
}

/// Watches a recording from another thread.
#[derive(Clone)]
pub struct Meter(Arc<Shared>);

impl Meter {
    /// How loud it is now (RMS).
    pub fn loudness(&self) -> f32 {
        f32::from_bits(self.0.level.load(Ordering::Relaxed))
    }

    pub fn failed(&self) -> bool {
        self.0.failed.load(Ordering::Relaxed)
    }
}

#[derive(Default)]
struct Shared {
    stop: AtomicBool,
    failed: AtomicBool,
    level: AtomicU32,
    /// Milliseconds from the start to the first sound; 0 until then.
    delay: AtomicU32,
    samples: Mutex<Vec<f32>>,
}

pub struct Recording {
    shared: Arc<Shared>,
    thread: JoinHandle<Result<()>>,
}

impl Recording {
    /// Starts at once; `device` is an id from [`devices`], or `None` for the Windows default.
    pub fn start(device: Option<String>) -> Recording {
        let shared = Arc::new(Shared::default());
        let ours = shared.clone();
        let thread = thread::spawn(move || {
            let result = record(device, &ours);
            ours.failed.store(result.is_err(), Ordering::Relaxed);
            result
        });
        Recording { shared, thread }
    }

    pub fn meter(&self) -> Meter {
        Meter(self.shared.clone())
    }

    /// The samples after the first `known`.
    pub fn since(&self, known: usize) -> Vec<f32> {
        let samples = self.shared.samples.lock().unwrap_or_else(PoisonError::into_inner);
        samples.get(known..).unwrap_or_default().to_vec()
    }

    /// Lets go of the microphone and drops the audio.
    pub fn discard(self) {
        self.shared.stop.store(true, Ordering::Relaxed);
    }

    /// How many milliseconds the microphone took to deliver its first sound.
    pub fn delay(&self) -> u32 {
        self.shared.delay.load(Ordering::Relaxed)
    }

    /// Waits for the last words: call it from a thread that may wait.
    pub fn finish(self) -> std::result::Result<Vec<f32>, String> {
        if !self.meter().failed() {
            thread::sleep(TAIL);
        }
        self.shared.stop.store(true, Ordering::Relaxed);
        match self.thread.join() {
            Ok(Ok(())) => Ok(std::mem::take(&mut *self.shared.samples.lock().unwrap_or_else(PoisonError::into_inner))),
            Ok(Err(e)) => Err(e.to_string()),
            Err(_) => Err("the recording thread stopped".into()),
        }
    }
}

struct Event(HANDLE);

impl Drop for Event {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

fn record(device: Option<String>, shared: &Shared) -> Result<()> {
    let start = Instant::now();
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let client: IAudioClient = open(device)?.Activate(CLSCTX_ALL, None)?;
        let format = WAVEFORMATEX {
            wFormatTag: 3, // 32-bit float
            nChannels: 1,
            nSamplesPerSec: SAMPLE_RATE as u32,
            nAvgBytesPerSec: SAMPLE_RATE as u32 * 4,
            nBlockAlign: 4,
            wBitsPerSample: 32,
            cbSize: 0,
        };
        let flags = AUDCLNT_STREAMFLAGS_EVENTCALLBACK
            | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
            | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 2_000_000, 0, &format, None)?;
        let ready = Event(CreateEventW(None, false, false, None)?);
        client.SetEventHandle(ready.0)?;
        let capture: IAudioCaptureClient = client.GetService()?;
        client.Start()?;
        let mut count = 0;
        let mut new = Vec::new();
        while !shared.stop.load(Ordering::Relaxed) && count < SAMPLE_RATE * LONGEST.as_secs() as usize {
            WaitForSingleObject(ready.0, 100);
            drain(&capture, &mut new)?;
            if !new.is_empty() {
                if count == 0 {
                    shared.delay.store(start.elapsed().as_millis() as u32, Ordering::Relaxed);
                }
                let rms = (new.iter().map(|s| s * s).sum::<f32>() / new.len() as f32).sqrt();
                shared.level.store(rms.to_bits(), Ordering::Relaxed);
                count += new.len();
                shared.samples.lock().unwrap_or_else(PoisonError::into_inner).append(&mut new);
            }
        }
        client.Stop()?;
        drain(&capture, &mut new)?;
        shared.samples.lock().unwrap_or_else(PoisonError::into_inner).append(&mut new);
        Ok(())
    }
}

fn drain(capture: &IAudioCaptureClient, samples: &mut Vec<f32>) -> Result<()> {
    unsafe {
        while capture.GetNextPacketSize()? > 0 {
            let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0, 0);
            capture.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
            if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                samples.resize(samples.len() + frames as usize, 0.0);
            } else {
                // SAFETY: the buffer holds `frames` mono floats until it is released.
                samples.extend_from_slice(std::slice::from_raw_parts(data as *const f32, frames as usize));
            }
            capture.ReleaseBuffer(frames)?;
        }
        Ok(())
    }
}

fn enumerator() -> Result<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}

/// Falls back to the default if the chosen microphone is unplugged.
fn open(device: Option<String>) -> Result<IMMDevice> {
    let all = enumerator()?;
    unsafe {
        if let Some(id) = device
            && let Ok(found) = all.GetDevice(&HSTRING::from(id))
            && found.GetState()? == DEVICE_STATE_ACTIVE
        {
            return Ok(found);
        }
        all.GetDefaultAudioEndpoint(eCapture, eConsole)
    }
}

/// The microphones that are plugged in. The calling thread must have COM started.
pub fn devices() -> Result<Vec<Device>> {
    unsafe {
        let list = enumerator()?.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)?;
        (0..list.GetCount()?)
            .map(|i| {
                let device = list.Item(i)?;
                let name = device.OpenPropertyStore(STGM_READ)?.GetValue(&PKEY_Device_FriendlyName)?;
                Ok(Device { id: take(device.GetId()?), name: take(PropVariantToStringAlloc(&name)?) })
            })
            .collect()
    }
}

/// Copies a string that Windows allocated, and frees it.
fn take(text: PWSTR) -> String {
    unsafe {
        let copy = text.to_string().unwrap_or_default();
        CoTaskMemFree(Some(text.0 as _));
        copy
    }
}
