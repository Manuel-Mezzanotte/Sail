//! How much memory Sail and its WebKit processes use, as Activity Monitor
//! counts it (`phys_footprint`), for the memory log.
//!
//! Each page runs in a `com.apple.WebKit.WebContent` process, with one for
//! the GPU and one for the network. macOS attributes them to the app that
//! made them (its "responsible" process): an app opened from the Finder is
//! responsible for itself. Sail started from a terminal shares the
//! terminal's; then only WebKit processes started after it (a higher
//! process number) count.

use std::ffi::{c_char, c_int, c_void};
use std::path::Path;

unsafe extern "C" {
    fn proc_listallpids(buffer: *mut c_void, size: c_int) -> c_int;
    fn proc_pid_rusage(pid: c_int, flavor: c_int, buffer: *mut c_void) -> c_int;
    fn proc_pidpath(pid: c_int, buffer: *mut c_void, size: u32) -> c_int;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    fn getpid() -> c_int;
    fn mach_timebase_info(info: *mut Timebase) -> c_int;
}

/// `mach_timebase_info_data_t`: ticks to nanoseconds.
#[repr(C)]
struct Timebase {
    numer: u32,
    denom: u32,
}

/// `RUSAGE_INFO_V4`; its `ri_phys_footprint` is the tenth 64-bit word,
/// after the 16-byte uuid and seven counters.
const RUSAGE_INFO_V4: c_int = 4;
const PHYS_FOOTPRINT_WORD: usize = 9;
/// `RTLD_DEFAULT`.
const DEFAULT_HANDLE: *mut c_void = -2isize as *mut c_void;

/// One process's memory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcessMemory {
    pub pid: i32,
    /// The executable's name, `sail` or `com.apple.WebKit.WebContent`…
    pub name: String,
    /// Bytes, as Activity Monitor shows them.
    pub footprint: u64,
}

/// A process's time on the processors so far (user and system), in
/// nanoseconds: `ri_user_time` and `ri_system_time`, the third and fourth
/// words, in ticks of the machine's clock.
pub fn cpu_time(pid: i32) -> Option<u64> {
    let mut info = [0u64; 64];
    // SAFETY: `info` is larger than `rusage_info_v4`, which the call fills.
    let read = unsafe { proc_pid_rusage(pid, RUSAGE_INFO_V4, info.as_mut_ptr().cast()) };
    if read != 0 {
        return None;
    }
    let mut timebase = Timebase { numer: 0, denom: 0 };
    // SAFETY: fills the two numbers.
    unsafe { mach_timebase_info(&mut timebase) };
    if timebase.denom == 0 {
        return None;
    }
    let ticks = u128::from(info[2]) + u128::from(info[3]);
    Some((ticks * u128::from(timebase.numer) / u128::from(timebase.denom)) as u64)
}

/// A process's memory, as Activity Monitor counts it.
pub fn footprint(pid: i32) -> Option<u64> {
    let mut info = [0u64; 64];
    // SAFETY: `info` is larger than `rusage_info_v4`, which the call fills.
    let read = unsafe { proc_pid_rusage(pid, RUSAGE_INFO_V4, info.as_mut_ptr().cast()) };
    (read == 0).then_some(info[PHYS_FOOTPRINT_WORD])
}

fn name(pid: i32) -> String {
    let mut path = [0u8; 4096];
    // SAFETY: the buffer has the room it says.
    let length = unsafe { proc_pidpath(pid, path.as_mut_ptr().cast(), path.len() as u32) };
    if length <= 0 {
        return String::new();
    }
    let path = String::from_utf8_lossy(&path[..length as usize]).into_owned();
    Path::new(&path)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or(path)
}

fn responsible_for(pid: i32) -> Option<i32> {
    type Responsible = unsafe extern "C" fn(c_int) -> c_int;
    // SAFETY: a symbol of libsystem, looked up by its C name.
    let symbol = unsafe { dlsym(DEFAULT_HANDLE, c"responsibility_get_pid_responsible_for_pid".as_ptr()) };
    if symbol.is_null() {
        return None;
    }
    // SAFETY: the symbol is that function, with this signature.
    let function: Responsible = unsafe { std::mem::transmute(symbol) };
    // SAFETY: plain call with a process number.
    let responsible = unsafe { function(pid) };
    (responsible > 0).then_some(responsible)
}

fn all_pids() -> Vec<i32> {
    // SAFETY: a null buffer asks only for the count.
    let count = unsafe { proc_listallpids(std::ptr::null_mut(), 0) }.max(0) as usize;
    let mut pids = vec![0i32; count * 2 + 64];
    let size = (pids.len() * std::mem::size_of::<i32>()) as c_int;
    // SAFETY: the buffer has the room it says.
    let filled = unsafe { proc_listallpids(pids.as_mut_ptr().cast(), size) }.max(0) as usize;
    pids.truncate(filled);
    pids.retain(|pid| *pid > 0);
    pids
}

/// Sail and the WebKit processes working for it, the largest first.
pub fn app_processes() -> Vec<ProcessMemory> {
    // SAFETY: plain call.
    let me = unsafe { getpid() };
    let owner = responsible_for(me);
    let mut processes: Vec<ProcessMemory> = all_pids()
        .into_iter()
        .filter_map(|pid| {
            if pid == me {
                return Some((pid, name(pid)));
            }
            let responsible = responsible_for(pid)?;
            let mine = responsible == me || (owner != Some(me) && Some(responsible) == owner && pid > me);
            if !mine {
                return None;
            }
            let name = name(pid);
            name.starts_with("com.apple.WebKit").then_some((pid, name))
        })
        .filter_map(|(pid, name)| {
            Some(ProcessMemory {
                pid,
                name,
                footprint: footprint(pid)?,
            })
        })
        .collect();
    processes.sort_by_key(|process| std::cmp::Reverse(process.footprint));
    processes
}

/// Sail's own memory by kind, from `/usr/bin/footprint`, in bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Breakdown {
    /// Owned by the GPU on Sail's behalf: GPUI's images, Metal buffers.
    pub graphics: u64,
    /// Surfaces shared with the GPU and the window server.
    pub iosurface: u64,
    /// Surfaces macOS may take back when it needs memory: not counted.
    pub iosurface_reclaimable: u64,
    /// Rust's and the frameworks' allocations.
    pub malloc: u64,
    /// WebKit's own allocations inside Sail's process.
    pub webkit_malloc: u64,
}

/// Runs `footprint` on Sail's process; takes about a second.
pub fn breakdown() -> Option<Breakdown> {
    // SAFETY: plain call.
    let me = unsafe { getpid() };
    let output = std::process::Command::new("/usr/bin/footprint")
        .args(["-p", &me.to_string()])
        .output()
        .ok()?;
    Some(parse_breakdown(&String::from_utf8_lossy(&output.stdout)))
}

/// Reads `footprint`'s table: dirty, clean and reclaimable sizes, regions,
/// then the category.
pub fn parse_breakdown(text: &str) -> Breakdown {
    let mut breakdown = Breakdown::default();
    for line in text.lines() {
        let words: Vec<&str> = line.split_whitespace().collect();
        if words.len() < 8 {
            continue;
        }
        let (Some(dirty), Some(reclaimable)) = (size(words[0], words[1]), size(words[4], words[5])) else {
            continue;
        };
        if words[6].parse::<u64>().is_err() {
            continue;
        }
        let category = words[7..].join(" ");
        if category.ends_with("(graphics)") {
            breakdown.graphics += dirty;
        } else if category == "IOSurface" {
            breakdown.iosurface += dirty;
            breakdown.iosurface_reclaimable += reclaimable;
        } else if category == "WebKit Malloc" {
            breakdown.webkit_malloc += dirty;
        } else if category.starts_with("Malloc") {
            breakdown.malloc += dirty;
        }
    }
    breakdown
}

fn size(number: &str, unit: &str) -> Option<u64> {
    let value: f64 = number.parse().ok()?;
    let scale = match unit {
        "B" => 1.,
        "KB" => 1024.,
        "MB" => 1024. * 1024.,
        "GB" => 1024. * 1024. * 1024.,
        _ => return None,
    };
    Some((value * scale) as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_footprints_table() {
        let text = "\
  Dirty      Clean  Reclaimable    Regions    Category
    ---        ---          ---        ---    ---
 111 MB        0 B       490 MB        333    IOSurface
 104 MB        0 B          0 B         58    Owned physical footprint (unmapped) (graphics)
  95 MB        0 B          0 B         49    Malloc Small
  32 MB        0 B          0 B         91    IOAccelerator (graphics)
 512 KB        0 B          0 B          4    Malloc Large
  30 MB        0 B       128 KB         11    WebKit Malloc
 442 MB      43 MB       490 MB      10193    TOTAL
";
        let breakdown = parse_breakdown(text);
        const MB: u64 = 1024 * 1024;
        assert_eq!(breakdown.iosurface, 111 * MB);
        assert_eq!(breakdown.iosurface_reclaimable, 490 * MB);
        assert_eq!(breakdown.graphics, 136 * MB);
        assert_eq!(breakdown.malloc, 95 * MB + 512 * 1024);
        assert_eq!(breakdown.webkit_malloc, 30 * MB);
    }

    #[test]
    fn this_process_has_a_footprint() {
        // SAFETY: plain call.
        let me = unsafe { getpid() };
        assert!(footprint(me).is_some_and(|bytes| bytes > 0));
        assert!(app_processes().iter().any(|process| process.pid == me));
    }
}
