//! Borrows the clipboard for a paste and gives it back.
use std::{thread::sleep, time::Duration};

use windows::{
    Win32::{
        Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND},
        System::{DataExchange::*, Memory::*},
    },
    core::{PCWSTR, Result, w},
};

const CF_UNICODETEXT: u32 = 13;

/// What was on the clipboard, in every format that is plain memory.
pub struct Saved(Vec<(u32, Vec<u8>)>);

struct Open;

impl Open {
    /// Another app may hold the clipboard for a moment.
    fn new(owner: HWND) -> Result<Open> {
        let mut tries = 0;
        loop {
            match unsafe { OpenClipboard(Some(owner)) } {
                Ok(()) => return Ok(Open),
                Err(e) if tries == 10 => return Err(e),
                Err(_) => sleep(Duration::from_millis(10)),
            }
            tries += 1;
        }
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        let _ = unsafe { CloseClipboard() };
    }
}

/// Changes whenever anyone writes to the clipboard.
pub fn version() -> u32 {
    unsafe { GetClipboardSequenceNumber() }
}

pub fn save(owner: HWND) -> Result<Saved> {
    let _open = Open::new(owner)?;
    let mut formats = Vec::new();
    let mut format = 0;
    loop {
        format = unsafe { EnumClipboardFormats(format) };
        if format == 0 {
            return Ok(Saved(formats));
        }
        // These are handles to drawings, not memory. Windows remakes the bitmap from the DIB we do keep.
        if matches!(format, 2 | 3 | 9 | 14 | 0x80..=0x8E | 0x300..=0x3FF) {
            continue;
        }
        if let Ok(handle) = unsafe { GetClipboardData(format) } {
            formats.extend(read(HGLOBAL(handle.0)).map(|bytes| (format, bytes)));
        }
    }
}

pub fn restore(owner: HWND, saved: &Saved) -> Result<()> {
    write(owner, saved.0.iter().map(|(format, bytes)| (*format, bytes.as_slice())))
}

/// Puts a dictation on the clipboard.
pub fn set_text(owner: HWND, text: &str) -> Result<()> {
    let bytes: Vec<u8> = text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
    write(owner, [(CF_UNICODETEXT, bytes.as_slice())].into_iter())
}

/// Everything we write stays out of clipboard history (Win+V) and cloud sync.
fn write<'a>(owner: HWND, formats: impl Iterator<Item = (u32, &'a [u8])>) -> Result<()> {
    let _open = Open::new(owner)?;
    unsafe { EmptyClipboard()? };
    let mut first_error = Ok(());
    for (format, bytes) in formats {
        let result = put(format, bytes);
        if first_error.is_ok() {
            first_error = result;
        }
    }
    for name in [
        w!("ExcludeClipboardContentFromMonitorProcessing"),
        w!("CanIncludeInClipboardHistory"),
        w!("CanUploadToCloudClipboard"),
    ] {
        let _ = put(register(name), &0u32.to_le_bytes());
    }
    first_error
}

fn register(name: PCWSTR) -> u32 {
    unsafe { RegisterClipboardFormatW(name) }
}

fn read(memory: HGLOBAL) -> Option<Vec<u8>> {
    unsafe {
        let start = GlobalLock(memory) as *const u8;
        if start.is_null() {
            return None;
        }
        // SAFETY: a locked block is readable for its whole size.
        let bytes = std::slice::from_raw_parts(start, GlobalSize(memory)).to_vec();
        let _ = GlobalUnlock(memory);
        Some(bytes)
    }
}

fn put(format: u32, bytes: &[u8]) -> Result<()> {
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1))?;
        let start = GlobalLock(memory) as *mut u8;
        if !start.is_null() {
            // SAFETY: the block was just allocated with room for all of `bytes`.
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), start, bytes.len());
            let _ = GlobalUnlock(memory);
            match SetClipboardData(format, Some(HANDLE(memory.0))) {
                Ok(_) => return Ok(()), // the clipboard owns the memory now
                Err(e) => {
                    let _ = GlobalFree(Some(memory));
                    return Err(e);
                }
            }
        }
        let error = windows::core::Error::from_thread();
        let _ = GlobalFree(Some(memory));
        Err(error)
    }
}
