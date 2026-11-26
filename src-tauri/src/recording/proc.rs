//! Child processes (ffmpeg/ffprobe): no console window, optional low
//! priority, and tied to our lifetime through a kill-on-close job object so a
//! crash never leaves an orphan ffmpeg recording the screen forever.

use std::io::Read;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Priority {
    Normal,
    /// Background work (replay buffer): never competes with the user's apps.
    Low,
}

pub fn command(exe: &Path, args: &[String], prio: Priority) -> Command {
    let mut c = Command::new(exe);
    c.args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
        let mut flags = CREATE_NO_WINDOW;
        if prio == Priority::Low {
            flags |= BELOW_NORMAL_PRIORITY_CLASS;
        }
        c.creation_flags(flags);
    }
    let _ = prio;
    c
}

/// Spawn with piped stdin/stdout/stderr and attach to the kill-on-close job.
pub fn spawn(exe: &Path, args: &[String], prio: Priority) -> std::io::Result<Child> {
    let child = command(exe, args, prio)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    job::adopt(&child);
    Ok(child)
}

/// Run to completion (dedicated threads only). Returns stdout, or the last
/// stderr lines on failure.
pub fn run(
    exe: &Path,
    args: &[String],
    prio: Priority,
    timeout: Duration,
) -> Result<String, String> {
    let mut child = command(exe, args, prio)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    job::adopt(&child);
    let mut out = child.stdout.take();
    let mut err = child.stderr.take();
    let out_t = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(o) = out.as_mut() {
            let _ = o.read_to_string(&mut s);
        }
        s
    });
    let err_t = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(e) = err.as_mut() {
            let _ = e.read_to_string(&mut s);
        }
        s
    });
    let t0 = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) if t0.elapsed() < timeout => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let stdout = out_t.join().unwrap_or_default();
    let stderr = err_t.join().unwrap_or_default();
    match status {
        Some(s) if s.success() => Ok(stdout),
        Some(s) => Err(tail(&stderr, 6).unwrap_or_else(|| format!("exit {s}"))),
        None => Err("tiempo de espera agotado".into()),
    }
}

/// Last `n` non-empty lines.
pub fn tail(text: &str, n: usize) -> Option<String> {
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    (!lines.is_empty()).then(|| lines[lines.len().saturating_sub(n)..].join(" | "))
}

#[cfg(windows)]
mod job {
    use once_cell::sync::Lazy;
    use std::ffi::c_void;
    use std::os::windows::io::AsRawHandle;

    #[repr(C)]
    struct BasicLimit {
        per_process_user_time_limit: i64,
        per_job_user_time_limit: i64,
        limit_flags: u32,
        minimum_working_set_size: usize,
        maximum_working_set_size: usize,
        active_process_limit: u32,
        affinity: usize,
        priority_class: u32,
        scheduling_class: u32,
    }

    #[repr(C)]
    struct ExtendedLimit {
        basic: BasicLimit,
        io: [u64; 6],
        process_memory_limit: usize,
        job_memory_limit: usize,
        peak_process_memory_used: usize,
        peak_job_memory_used: usize,
    }

    const JOB_OBJECT_EXTENDED_LIMIT_INFORMATION: i32 = 9;
    const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x2000;

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateJobObjectW(attrs: *const c_void, name: *const u16) -> *mut c_void;
        fn SetInformationJobObject(
            job: *mut c_void,
            class: i32,
            info: *const c_void,
            len: u32,
        ) -> i32;
        fn AssignProcessToJobObject(job: *mut c_void, process: *mut c_void) -> i32;
    }

    /// The job handle lives for the whole process; Windows closes it when we
    /// exit (or crash), which kills every adopted child.
    static JOB: Lazy<usize> = Lazy::new(|| unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if job.is_null() {
            return 0;
        }
        let mut info: ExtendedLimit = std::mem::zeroed();
        info.basic.limit_flags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let ok = SetInformationJobObject(
            job,
            JOB_OBJECT_EXTENDED_LIMIT_INFORMATION,
            &info as *const _ as *const c_void,
            std::mem::size_of::<ExtendedLimit>() as u32,
        );
        if ok == 0 {
            log::warn!("recording: job object limits failed");
        }
        job as usize
    });

    pub fn adopt(child: &std::process::Child) {
        let job = *JOB;
        if job == 0 {
            return;
        }
        unsafe {
            if AssignProcessToJobObject(job as *mut c_void, child.as_raw_handle() as *mut c_void)
                == 0
            {
                log::warn!("recording: could not attach ffmpeg to the job object");
            }
        }
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn struct_layout_matches_win64() {
            if cfg!(target_pointer_width = "64") {
                assert_eq!(std::mem::size_of::<super::BasicLimit>(), 64);
                assert_eq!(std::mem::size_of::<super::ExtendedLimit>(), 144);
            }
        }
    }
}

#[cfg(not(windows))]
mod job {
    pub fn adopt(_child: &std::process::Child) {}
}

#[cfg(test)]
mod tests {
    #[test]
    fn tail_keeps_last_lines() {
        assert_eq!(super::tail("a\n\nb\nc\n", 2).as_deref(), Some("b | c"));
        assert_eq!(super::tail("  \n", 2), None);
    }
}
