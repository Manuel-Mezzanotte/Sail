// The memory of a Sail and of the WebKit processes that work for it (pages,
// GPU, network), as Activity Monitor counts it (`phys_footprint`):
//
//   swift scripts/memory.swift <pid of sail>
//
// macOS attributes the WebKit processes to the app that made them, its
// "responsible" process. A Sail opened from the Finder is responsible for
// itself; one started from a terminal shares the terminal's, so then only
// processes born after Sail count. Other browsers' processes never do.
import Darwin
import Foundation

typealias Responsible = @convention(c) (pid_t) -> pid_t
let responsibleFor = unsafeBitCast(
    dlsym(dlopen(nil, RTLD_NOW), "responsibility_get_pid_responsible_for_pid"),
    to: Responsible.self
)

func startTime(_ pid: pid_t) -> UInt64 {
    var info = proc_bsdinfo()
    let size = Int32(MemoryLayout<proc_bsdinfo>.size)
    guard proc_pidinfo(pid, PROC_PIDTBSDINFO, 0, &info, size) == size else { return 0 }
    return info.pbi_start_tvsec
}

func footprint(_ pid: pid_t) -> UInt64 {
    var info = rusage_info_v4()
    let ok = withUnsafeMutablePointer(to: &info) { pointer in
        pointer.withMemoryRebound(to: rusage_info_t?.self, capacity: 1) {
            proc_pid_rusage(pid, RUSAGE_INFO_V4, $0)
        }
    }
    return ok == 0 ? info.ri_phys_footprint : 0
}

func name(_ pid: pid_t) -> String {
    var path = [CChar](repeating: 0, count: 4096)
    proc_pidpath(pid, &path, 4096)
    return String(cString: path).components(separatedBy: "/").last ?? "?"
}

guard CommandLine.arguments.count == 2, let sail = pid_t(CommandLine.arguments[1]) else {
    FileHandle.standardError.write("usage: memory.swift <pid>\n".data(using: .utf8)!)
    exit(1)
}
let owner = responsibleFor(sail)
let born = startTime(sail)
var count = proc_listallpids(nil, 0)
var pids = [pid_t](repeating: 0, count: Int(count) * 2)
count = proc_listallpids(&pids, Int32(pids.count * MemoryLayout<pid_t>.size))

var rows: [(String, UInt64, pid_t)] = []
for pid in pids.prefix(Int(count)) where pid > 0 {
    let mine = pid == sail
        || responsibleFor(pid) == sail
        || (owner != sail && responsibleFor(pid) == owner && startTime(pid) >= born
            && name(pid).hasPrefix("com.apple.WebKit"))
    if mine { rows.append((name(pid), footprint(pid), pid)) }
}
rows.sort { $0.1 > $1.1 }
var total: UInt64 = 0
for (process, bytes, pid) in rows {
    total += bytes
    print(String(format: "%7d  %6llu MB  %@", pid, bytes / 1_048_576, process))
}
print(String(format: "  totale  %6llu MB", total / 1_048_576))
