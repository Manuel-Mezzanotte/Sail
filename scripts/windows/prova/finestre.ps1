Add-Type @'
using System; using System.Text; using System.Runtime.InteropServices; using System.Collections.Generic;
public class SailWindows {
  public delegate bool EnumProc(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc f, IntPtr l);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern IntPtr GetWindow(IntPtr h, uint c);
  [DllImport("user32.dll")] public static extern long GetWindowLongPtr(IntPtr h, int i);
  [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr v);
  public struct RECT { public int L, T, R, B; }
  public static List<string> List(uint pid) {
    var lines = new List<string>();
    EnumWindows((h, l) => { uint p; GetWindowThreadProcessId(h, out p); if (p == pid) { RECT r; GetWindowRect(h, out r);
      var c = new StringBuilder(128); GetClassName(h, c, 128);
      lines.Add(String.Format("{0} {1} visible={2} rect=({3},{4})-({5},{6}) owner={7} style={8:X} ex={9:X}", h, c, IsWindowVisible(h), r.L, r.T, r.R, r.B, GetWindow(h, 4), GetWindowLongPtr(h, -16), GetWindowLongPtr(h, -20))); } return true; }, IntPtr.Zero);
    return lines;
  }
}
'@
[SailWindows]::SetProcessDpiAwarenessContext([IntPtr]-4) | Out-Null
$p = Get-Process sail | Where-Object { $_.Path -eq "C:\src\Sail\target\debug\sail.exe" } | Select-Object -First 1
"sail $($p.Id)"
[SailWindows]::List([uint32]$p.Id)
