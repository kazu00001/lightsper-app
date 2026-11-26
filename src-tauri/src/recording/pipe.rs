//! Outbound named pipe that ffmpeg opens as a regular input file
//! (`-i \\.\pipe\ct-…`). One instance per audio source per segment.

#[cfg(windows)]
mod imp {
    use std::io;
    use windows::core::HSTRING;
    use windows::Win32::Foundation::{
        CloseHandle, ERROR_PIPE_CONNECTED, HANDLE, INVALID_HANDLE_VALUE,
    };
    use windows::Win32::Storage::FileSystem::{
        WriteFile, FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_OUTBOUND,
    };
    use windows::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, PIPE_TYPE_BYTE, PIPE_WAIT,
    };

    pub struct PipeServer {
        handle: isize,
        pub name: String,
    }

    // The handle is only used by the thread that owns the server.
    unsafe impl Send for PipeServer {}

    impl PipeServer {
        pub fn create(tag: &str) -> io::Result<PipeServer> {
            let name = format!(
                r"\\.\pipe\captiontool-{}-{tag}",
                uuid::Uuid::new_v4().simple()
            );
            // 2 MiB buffer ≈ 5 s of 48 kHz stereo f32: ffmpeg can stall briefly
            // (encoder init) without blocking the capture thread.
            let h = unsafe {
                CreateNamedPipeW(
                    &HSTRING::from(name.as_str()),
                    PIPE_ACCESS_OUTBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE,
                    PIPE_TYPE_BYTE | PIPE_WAIT,
                    1,
                    2 << 20,
                    0,
                    0,
                    None,
                )
            };
            if h == INVALID_HANDLE_VALUE || h.is_invalid() {
                return Err(io::Error::last_os_error());
            }
            Ok(PipeServer {
                handle: h.0 as isize,
                name,
            })
        }

        fn h(&self) -> HANDLE {
            HANDLE(self.handle as *mut _)
        }

        /// Block until ffmpeg opens the pipe.
        pub fn connect(&self) -> io::Result<()> {
            match unsafe { ConnectNamedPipe(self.h(), None) } {
                Ok(()) => Ok(()),
                Err(e) if e.code() == ERROR_PIPE_CONNECTED.to_hresult() => Ok(()),
                Err(e) => Err(io::Error::other(e)),
            }
        }

        pub fn write_all(&self, mut buf: &[u8]) -> io::Result<()> {
            while !buf.is_empty() {
                let mut n = 0u32;
                unsafe { WriteFile(self.h(), Some(buf), Some(&mut n), None) }
                    .map_err(io::Error::other)?;
                if n == 0 {
                    return Err(io::Error::new(io::ErrorKind::WriteZero, "pipe closed"));
                }
                buf = &buf[n as usize..];
            }
            Ok(())
        }
    }

    /// Release a thread blocked in `connect` (ffmpeg died before opening).
    pub fn unblock(name: &str) {
        let _ = std::fs::OpenOptions::new().read(true).open(name);
    }

    impl Drop for PipeServer {
        fn drop(&mut self) {
            unsafe {
                let _ = CloseHandle(self.h());
            }
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use std::io;

    pub struct PipeServer {
        pub name: String,
    }

    impl PipeServer {
        pub fn create(_tag: &str) -> io::Result<PipeServer> {
            Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "named pipes are Windows-only",
            ))
        }
        pub fn connect(&self) -> io::Result<()> {
            Err(io::Error::new(io::ErrorKind::Unsupported, "unsupported"))
        }
        pub fn write_all(&self, _buf: &[u8]) -> io::Result<()> {
            Err(io::Error::new(io::ErrorKind::Unsupported, "unsupported"))
        }
    }

    pub fn unblock(_name: &str) {}
}

pub use imp::*;
