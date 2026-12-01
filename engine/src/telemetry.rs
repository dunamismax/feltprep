//! Cross-platform process memory telemetry (peak and current resident set size).
//!
//! Uses OS-native APIs with zero extra crate dependencies:
//! - **macOS**: `mach_task_basic_info` (`resident_size`, `resident_size_max`) plus
//!   `getrusage(RUSAGE_SELF)` (`ru_maxrss`, reported in bytes on Darwin).
//! - **Linux**: `/proc/self/status` (`VmHWM` peak RSS and `VmRSS` current RSS, KiB).
//! - **Windows**: `K32GetProcessMemoryInfo` (`PeakWorkingSetSize` and `WorkingSetSize`).
//! - **Other targets** (including `wasm32`): returns `None`.

/// Snapshot of the current process's resident memory usage, in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProcessMemory {
    /// High-water mark of resident physical memory for the process, in bytes.
    pub peak_rss_bytes: u64,
    /// Current resident physical memory for the process, in bytes (when available).
    pub current_rss_bytes: Option<u64>,
}

/// Returns the process high-water resident set size (peak RSS) in bytes, if
/// supported on the current platform.
pub fn peak_rss_bytes() -> Option<u64> {
    process_memory().map(|m| m.peak_rss_bytes)
}

/// Returns the current process resident set size (RSS) in bytes, if supported
/// on the current platform.
pub fn current_rss_bytes() -> Option<u64> {
    process_memory().and_then(|m| m.current_rss_bytes)
}

/// Returns both peak and current resident set size for this process, in bytes.
pub fn process_memory() -> Option<ProcessMemory> {
    platform::process_memory()
}

#[cfg(target_os = "macos")]
mod platform {
    use super::ProcessMemory;
    use std::mem::MaybeUninit;

    const MACH_TASK_BASIC_INFO: u32 = 20;
    const MACH_TASK_BASIC_INFO_COUNT: u32 = 12;
    const KERN_SUCCESS: i32 = 0;
    const RUSAGE_SELF: i32 = 0;

    #[repr(C)]
    struct TimeValue {
        seconds: i32,
        microseconds: i32,
    }

    #[repr(C)]
    struct MachTaskBasicInfo {
        virtual_size: u64,
        resident_size: u64,
        resident_size_max: u64,
        user_time: TimeValue,
        system_time: TimeValue,
        policy: i32,
        suspend_count: i32,
    }

    #[repr(C)]
    struct Timeval {
        tv_sec: i64,
        tv_usec: i32,
        _pad: i32,
    }

    #[repr(C)]
    struct Rusage {
        ru_utime: Timeval,
        ru_stime: Timeval,
        ru_maxrss: i64,
        ru_ixrss: i64,
        ru_idrss: i64,
        ru_isrss: i64,
        ru_minflt: i64,
        ru_majflt: i64,
        ru_nswap: i64,
        ru_inblock: i64,
        ru_oublock: i64,
        ru_msgsnd: i64,
        ru_msgrcv: i64,
        ru_nsignals: i64,
        ru_nvcsw: i64,
        ru_nivcsw: i64,
    }

    extern "C" {
        static mach_task_self_: u32;
        fn task_info(
            target_task: u32,
            flavor: u32,
            task_info_out: *mut MachTaskBasicInfo,
            task_info_out_cnt: *mut u32,
        ) -> i32;
        fn getrusage(who: i32, usage: *mut Rusage) -> i32;
    }

    fn mach_info() -> Option<(u64, u64)> {
        let mut info = MaybeUninit::<MachTaskBasicInfo>::zeroed();
        let mut count = MACH_TASK_BASIC_INFO_COUNT;
        // SAFETY: `mach_task_self_` is libSystem's read-only process task port;
        // `info` matches `struct mach_task_basic_info` (48 bytes = 12 u32 words)
        // and `count` is initialized to `MACH_TASK_BASIC_INFO_COUNT`.
        let kr = unsafe { task_info(mach_task_self_, MACH_TASK_BASIC_INFO, info.as_mut_ptr(), &mut count) };
        if kr != KERN_SUCCESS {
            return None;
        }
        // SAFETY: `task_info` returned `KERN_SUCCESS` and populated `info`.
        let info = unsafe { info.assume_init() };
        Some((info.resident_size, info.resident_size_max))
    }

    fn rusage_maxrss_bytes() -> Option<u64> {
        let mut usage = MaybeUninit::<Rusage>::zeroed();
        // SAFETY: `usage` matches Darwin's `struct rusage` (144 bytes).
        let rc = unsafe { getrusage(RUSAGE_SELF, usage.as_mut_ptr()) };
        if rc != 0 {
            return None;
        }
        // SAFETY: `getrusage` returned 0 and populated `usage`. On macOS `ru_maxrss` is bytes.
        let usage = unsafe { usage.assume_init() };
        u64::try_from(usage.ru_maxrss).ok()
    }

    pub(super) fn process_memory() -> Option<ProcessMemory> {
        let mach = mach_info();
        let rusage_peak = rusage_maxrss_bytes();
        let (current_rss_bytes, mach_peak) = match mach {
            Some((cur, peak)) => (Some(cur), Some(peak)),
            None => (None, None),
        };
        let peak_rss_bytes = match (mach_peak, rusage_peak) {
            (Some(a), Some(b)) => a.max(b),
            (Some(a), None) => a,
            (None, Some(b)) => b,
            (None, None) => return None,
        };
        Some(ProcessMemory { peak_rss_bytes, current_rss_bytes })
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use super::ProcessMemory;

    fn parse_kib_field(status: &str, key: &str) -> Option<u64> {
        let line = status.lines().find(|l| l.starts_with(key))?;
        let kib = line.split_whitespace().nth(1)?.parse::<u64>().ok()?;
        kib.checked_mul(1024)
    }

    pub(super) fn process_memory() -> Option<ProcessMemory> {
        let status = std::fs::read_to_string("/proc/self/status").ok()?;
        let peak_rss_bytes = parse_kib_field(&status, "VmHWM:")?;
        let current_rss_bytes = parse_kib_field(&status, "VmRSS:");
        Some(ProcessMemory { peak_rss_bytes, current_rss_bytes })
    }
}

#[cfg(windows)]
mod platform {
    use super::ProcessMemory;

    #[repr(C)]
    #[derive(Default)]
    struct ProcessMemoryCounters {
        cb: u32,
        page_fault_count: u32,
        peak_working_set_size: usize,
        working_set_size: usize,
        quota_peak_paged_pool_usage: usize,
        quota_paged_pool_usage: usize,
        quota_peak_non_paged_pool_usage: usize,
        quota_non_paged_pool_usage: usize,
        pagefile_usage: usize,
        peak_pagefile_usage: usize,
    }

    extern "system" {
        fn GetCurrentProcess() -> isize;
        fn K32GetProcessMemoryInfo(
            process: isize,
            counters: *mut ProcessMemoryCounters,
            cb: u32,
        ) -> i32;
    }

    pub(super) fn process_memory() -> Option<ProcessMemory> {
        let mut c = ProcessMemoryCounters {
            cb: std::mem::size_of::<ProcessMemoryCounters>() as u32,
            ..Default::default()
        };
        // SAFETY: `c` matches `PROCESS_MEMORY_COUNTERS` and `cb` is its byte size;
        // `GetCurrentProcess()` always returns a valid pseudo-handle.
        let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, c.cb) };
        if ok == 0 {
            return None;
        }
        Some(ProcessMemory {
            peak_rss_bytes: c.peak_working_set_size as u64,
            current_rss_bytes: Some(c.working_set_size as u64),
        })
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
mod platform {
    use super::ProcessMemory;

    pub(super) fn process_memory() -> Option<ProcessMemory> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(any(target_os = "macos", target_os = "linux", windows))]
    #[test]
    fn peak_rss_reports_nonzero_and_tracks_allocation() {
        let before = process_memory().expect("RSS telemetry must work on desktop OS");
        assert!(before.peak_rss_bytes > 0, "peak RSS should be positive");
        if let Some(cur) = before.current_rss_bytes {
            assert!(cur > 0, "current RSS should be positive");
            assert!(
                before.peak_rss_bytes >= cur,
                "peak RSS ({}) must be >= current RSS ({cur})",
                before.peak_rss_bytes
            );
        }

        // Touch 16 MiB of pages so the OS maps them into resident physical memory.
        let mut buf = vec![0u8; 16 * 1024 * 1024];
        for (i, byte) in buf.iter_mut().step_by(4096).enumerate() {
            *byte = (i & 0xff) as u8;
        }
        std::hint::black_box(&buf);

        let after = peak_rss_bytes().expect("peak RSS available");
        assert!(
            after >= 16 * 1024 * 1024,
            "peak RSS ({after} B) should be at least the 16 MiB touched buffer"
        );
    }
}
