//! Downloading over HTTPS with Windows' own WinHTTP, which follows the system's proxy and certificates.
use std::{ffi::c_void, ptr::null_mut};

use windows::{
    Win32::Networking::WinHttp::*,
    core::{Error, HSTRING, PCWSTR, w},
};

struct Handle(*mut c_void);

impl Handle {
    fn new(handle: *mut c_void) -> Result<Handle, String> {
        if handle.is_null() { Err(Error::from_thread().to_string()) } else { Ok(Handle(handle)) }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

/// Fetches `https://{host}{path}`, telling `progress` how many bytes have arrived. Gives up beyond `largest` bytes.
pub fn get(host: &str, path: &str, largest: usize, progress: impl Fn(usize)) -> Result<Vec<u8>, String> {
    let text = |e: Error| e.to_string();
    unsafe {
        let session = Handle::new(WinHttpOpen(
            PCWSTR::null(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        ))?;
        WinHttpSetTimeouts(session.0, 15_000, 15_000, 15_000, 30_000).map_err(text)?;
        let connection = Handle::new(WinHttpConnect(session.0, &HSTRING::from(host), INTERNET_DEFAULT_HTTPS_PORT, 0))?;
        let request = Handle::new(WinHttpOpenRequest(
            connection.0,
            w!("GET"),
            &HSTRING::from(path),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0).map_err(text)?;
        WinHttpReceiveResponse(request.0, null_mut()).map_err(text)?;
        let (mut status, mut size) = (0u32, size_of::<u32>() as u32);
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut status as *mut u32 as _),
            &mut size,
            null_mut(),
        )
        .map_err(text)?;
        if status != 200 {
            return Err(format!("the server answered {status}"));
        }
        let (mut all, mut part) = (Vec::new(), vec![0u8; 1 << 16]);
        loop {
            let mut read = 0;
            WinHttpReadData(request.0, part.as_mut_ptr() as _, part.len() as u32, &mut read).map_err(text)?;
            if read == 0 {
                return Ok(all);
            }
            all.extend_from_slice(&part[..read as usize]);
            if all.len() > largest {
                return Err("more data than expected".into());
            }
            progress(all.len());
        }
    }
}
