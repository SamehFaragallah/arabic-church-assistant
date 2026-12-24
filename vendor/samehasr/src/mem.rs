//! Memory: what the process holds, and letting go of a model's mapped weights between uses (they stay in the
//! system's file cache and come back quickly; under memory pressure the system can reuse that memory).

/// (memory held now, peak), in MB: the working set on Windows, the resident size on Macs and Linux.
pub fn resident_mb() -> (f64, f64) {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
        use windows_sys::Win32::System::Threading::GetCurrentProcess;
        let mut c: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
        c.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, c.cb);
        (c.WorkingSetSize as f64 / 1e6, c.PeakWorkingSetSize as f64 / 1e6)
    }
    #[cfg(target_os = "macos")]
    unsafe {
        let mut info: libc::mach_task_basic_info = std::mem::zeroed();
        let mut count = (std::mem::size_of::<libc::mach_task_basic_info>() / std::mem::size_of::<libc::natural_t>()) as libc::mach_msg_type_number_t;
        #[allow(deprecated)]
        let task = libc::mach_task_self();
        let now = if libc::task_info(task, libc::MACH_TASK_BASIC_INFO, &mut info as *mut _ as libc::task_info_t, &mut count) == 0 {
            info.resident_size as f64 / 1e6
        } else {
            0.0
        };
        let mut ru: libc::rusage = std::mem::zeroed();
        libc::getrusage(libc::RUSAGE_SELF, &mut ru);
        (now, ru.ru_maxrss as f64 / 1e6) // (bytes on a Mac)
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let page = 4096.0;
        let now = std::fs::read_to_string("/proc/self/statm").ok().and_then(|s| s.split_whitespace().nth(1).and_then(|v| v.parse::<f64>().ok())).unwrap_or(0.0) * page / 1e6;
        let mut ru: libc::rusage = unsafe { std::mem::zeroed() };
        unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut ru) };
        (now, ru.ru_maxrss as f64 / 1e3)
    }
}

/// The private (not shared, not file-backed) memory, MB: what a model copied into the program.
pub fn private_mb() -> f64 {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
        use windows_sys::Win32::System::Threading::GetCurrentProcess;
        let mut c: PROCESS_MEMORY_COUNTERS_EX = std::mem::zeroed();
        c.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c as *mut _ as *mut _, c.cb);
        c.PrivateUsage as f64 / 1e6
    }
    #[cfg(not(windows))]
    {
        0.0
    }
}

/// Lets go of mapped pages (they leave the process; the system keeps them cached while it can).
pub fn drop_pages(p: *const u8, len: usize) {
    if len == 0 {
        return;
    }
    #[cfg(windows)]
    unsafe {
        // (VirtualUnlock on pages that are not locked takes them out of the working set)
        windows_sys::Win32::System::Memory::VirtualUnlock(p as _, len);
    }
    #[cfg(unix)]
    unsafe {
        let page = 4096usize;
        let start = (p as usize) / page * page;
        let end = (p as usize + len).div_ceil(page) * page;
        libc::madvise(start as *mut libc::c_void, end - start, libc::MADV_DONTNEED);
    }
}

/// Asks for mapped pages to be read in ahead of use.
pub fn prefetch(p: *const u8, len: usize) {
    if len == 0 {
        return;
    }
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Memory::{PrefetchVirtualMemory, WIN32_MEMORY_RANGE_ENTRY};
        use windows_sys::Win32::System::Threading::GetCurrentProcess;
        let mut e = WIN32_MEMORY_RANGE_ENTRY { VirtualAddress: p as _, NumberOfBytes: len };
        PrefetchVirtualMemory(GetCurrentProcess(), 1, &mut e, 0);
    }
    #[cfg(unix)]
    unsafe {
        let page = 4096usize;
        let start = (p as usize) / page * page;
        let end = (p as usize + len).div_ceil(page) * page;
        libc::madvise(start as *mut libc::c_void, end - start, libc::MADV_WILLNEED);
    }
}
