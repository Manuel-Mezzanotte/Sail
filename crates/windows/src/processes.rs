//! The memory and the time of the processor of Sail's processes, as Task
//! Manager counts them. WebView2's own processes (one browser, one GPU,
//! one per site…) join the list with phase 7 of `docs/PIANO-WINDOWS.md`.

use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE};
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX};
use windows::Win32::System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};

pub use sail_web::processes::{Breakdown, ProcessMemory};

fn with_process<T>(pid: i32, read: impl FnOnce(HANDLE) -> Option<T>) -> Option<T> {
    // SAFETY: a handle opened to read, closed after.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid as u32).ok()?;
        let value = read(process);
        let _ = CloseHandle(process);
        value
    }
}

/// A process's private memory, in bytes, as Task Manager's «Memoria»
/// column shows it.
pub fn footprint(pid: i32) -> Option<u64> {
    with_process(pid, |process| {
        let mut counters = PROCESS_MEMORY_COUNTERS_EX::default();
        let size = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        // SAFETY: the counters are as large as the size says.
        unsafe { GetProcessMemoryInfo(process, (&raw mut counters).cast::<PROCESS_MEMORY_COUNTERS>(), size) }.ok()?;
        Some(counters.PrivateUsage as u64)
    })
}

/// The time a process has used the processor, in nanoseconds.
pub fn cpu_time(pid: i32) -> Option<u64> {
    with_process(pid, |process| {
        let (mut created, mut ended, mut kernel, mut user) =
            (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
        // SAFETY: four times to write, as the call wants.
        unsafe { GetProcessTimes(process, &mut created, &mut ended, &mut kernel, &mut user) }.ok()?;
        let hundreds = |time: FILETIME| (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime);
        Some((hundreds(kernel) + hundreds(user)) * 100)
    })
}

/// Sail's processes with their memory: for now Sail's own.
pub fn app_processes() -> Vec<ProcessMemory> {
    let pid = std::process::id() as i32;
    vec![ProcessMemory { pid, name: "sail".into(), footprint: footprint(pid).unwrap_or_default() }]
}

/// Sail's own memory by kind: Windows does not tell it this way.
pub fn breakdown() -> Option<Breakdown> {
    None
}
