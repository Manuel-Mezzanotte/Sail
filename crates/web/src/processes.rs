//! The memory of Sail and of its engine's processes, as the memory log
//! writes it: the same on every system.

/// One process's memory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcessMemory {
    pub pid: i32,
    /// The executable's name: `sail`, `com.apple.WebKit.WebContent`, `msedgewebview2`…
    pub name: String,
    /// What it does for Sail, as the memory log adds it up.
    pub kind: ProcessKind,
    /// Bytes, as Activity Monitor (or Task Manager) shows them.
    pub footprint: u64,
}

/// What a process does for Sail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProcessKind {
    /// Sail itself.
    Sail,
    /// The engine's processes that run the pages.
    Pages,
    /// The engine's process that draws.
    Graphics,
    /// The engine's process for the network.
    Network,
    /// Any other of the engine's processes.
    Other,
}

/// Sail's own memory by kind, in bytes (on the Mac from `/usr/bin/footprint`;
/// a system that cannot tell leaves zeros).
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
