//! Named pipe server/client. One instance per agent, many short-lived clients.

use std::io::{self, Read, Write};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{
    CloseHandle, ERROR_FILE_NOT_FOUND, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, ERROR_PIPE_LISTENING,
    HANDLE, INVALID_HANDLE_VALUE,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_GENERIC_READ, FILE_GENERIC_WRITE,
    FILE_SHARE_NONE, OPEN_EXISTING, PIPE_ACCESS_DUPLEX, ReadFile, WriteFile,
};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, NAMED_PIPE_MODE, PIPE_NOWAIT, PIPE_READMODE_BYTE,
    PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, SetNamedPipeHandleState,
    WaitNamedPipeW,
};
use windows::core::PCWSTR;

const BUFFER_SIZE: u32 = 64 * 1024;

fn pipe_path(name: &str) -> String {
    format!(r"\\.\pipe\{name}")
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn io_err(err: &windows::core::Error) -> io::Error {
    io::Error::from_raw_os_error(err.code().0)
}

pub struct PipeServer {
    path: String,
}

impl PipeServer {
    pub fn bind(name: &str) -> io::Result<Self> {
        if name.is_empty() {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "empty pipe name"));
        }
        Ok(Self {
            path: pipe_path(name),
        })
    }

    /// Wait up to `timeout` for a client. Returns `WouldBlock` when nobody connects.
    pub fn accept(&self, timeout: Duration) -> io::Result<PipeConn> {
        let wide = to_wide(&self.path);
        let handle = unsafe {
            CreateNamedPipeW(
                PCWSTR(wide.as_ptr()),
                PIPE_ACCESS_DUPLEX,
                NAMED_PIPE_MODE(
                    PIPE_TYPE_BYTE.0
                        | PIPE_READMODE_BYTE.0
                        | PIPE_NOWAIT.0
                        | PIPE_REJECT_REMOTE_CLIENTS.0,
                ),
                // Many sequential + concurrent clients on the same name.
                PIPE_UNLIMITED_INSTANCES,
                BUFFER_SIZE,
                BUFFER_SIZE,
                0,
                None,
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }

        let started = Instant::now();
        loop {
            match unsafe { ConnectNamedPipe(handle, None) } {
                Ok(()) => break,
                Err(err) if err.code() == ERROR_PIPE_CONNECTED.into() => break,
                Err(err) if err.code() == ERROR_PIPE_LISTENING.into() => {
                    if started.elapsed() >= timeout {
                        unsafe {
                            let _ = CloseHandle(handle);
                        }
                        return Err(io::Error::new(
                            io::ErrorKind::WouldBlock,
                            "no client connected before timeout",
                        ));
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(err) => {
                    unsafe {
                        let _ = CloseHandle(handle);
                    }
                    return Err(io_err(&err));
                }
            }
        }

        // Switch this instance back to blocking mode for normal IO.
        let mode = NAMED_PIPE_MODE(PIPE_READMODE_BYTE.0);
        if let Err(err) = unsafe { SetNamedPipeHandleState(handle, Some(&mode), None, None) } {
            unsafe {
                let _ = CloseHandle(handle);
            }
            return Err(io_err(&err));
        }

        Ok(PipeConn { handle })
    }
}

pub struct PipeClient;

impl PipeClient {
    pub fn connect(name: &str, timeout: Duration) -> io::Result<PipeConn> {
        let path = pipe_path(name);
        let wide = to_wide(&path);
        let started = Instant::now();

        loop {
            let handle = unsafe {
                CreateFileW(
                    PCWSTR(wide.as_ptr()),
                    FILE_GENERIC_READ.0 | FILE_GENERIC_WRITE.0,
                    FILE_SHARE_NONE,
                    None,
                    OPEN_EXISTING,
                    FILE_ATTRIBUTE_NORMAL,
                    None,
                )
            };

            match handle {
                Ok(h) if h != INVALID_HANDLE_VALUE => return Ok(PipeConn { handle: h }),
                Ok(_) => {}
                Err(err) if err.code() == ERROR_PIPE_BUSY.into() || err.code() == ERROR_FILE_NOT_FOUND.into() => {}
                Err(err) => return Err(io_err(&err)),
            }

            if started.elapsed() >= timeout {
                return Err(io::Error::new(
                    io::ErrorKind::WouldBlock,
                    "pipe server not reachable before timeout",
                ));
            }
            let _ = unsafe { WaitNamedPipeW(PCWSTR(wide.as_ptr()), 50) };
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

#[derive(Debug)]
pub struct PipeConn {
    handle: HANDLE,
}

impl Read for PipeConn {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut read = 0u32;
        unsafe { ReadFile(self.handle, Some(buf), Some(&mut read), None) }.map_err(|e| io_err(&e))?;
        Ok(read as usize)
    }
}

impl Write for PipeConn {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let mut written = 0u32;
        unsafe { WriteFile(self.handle, Some(buf), Some(&mut written), None) }
            .map_err(|e| io_err(&e))?;
        Ok(written as usize)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// PipeConn owns a kernel handle; moving it to another thread is safe.
// SAFETY: `handle` is uniquely owned and closed exactly once in `Drop`.
unsafe impl Send for PipeConn {}

impl Drop for PipeConn {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.handle);
        }
    }
}



