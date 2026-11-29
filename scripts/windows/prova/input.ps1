# Clicks and keys for Sail's trial run, in the desktop's session:
# each line of C:\src\prova\input.txt is "click x y", "rightclick x y", "ctrlclick x y", "move x y",
# "scroll x y notches" (negative: down), "key ctrl+t", "type text" or
# "wait ms".
Add-Type @'
using System; using System.Runtime.InteropServices;
public class SailInput {
  [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr v);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, uint dx, uint dy, uint d, UIntPtr e);
  [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr e);
  [DllImport("user32.dll")] public static extern int GetSystemMetrics(int index);
}
'@
[SailInput]::SetProcessDpiAwarenessContext([IntPtr]-4) | Out-Null
$names = @{ ctrl = 0x11; shift = 0x10; alt = 0x12; enter = 0x0D; esc = 0x1B; tab = 0x09; space = 0x20
            pageup = 0x21; pagedown = 0x22; end = 0x23; home = 0x24; f4 = 0x73; f5 = 0x74; f11 = 0x7A; f12 = 0x7B }
foreach ($line in Get-Content C:\src\prova\input.txt) {
  $parts = $line.Trim() -split '\s+'
  switch ($parts[0]) {
    'click' { [SailInput]::SetCursorPos([int]$parts[1], [int]$parts[2]) | Out-Null; Start-Sleep -Milliseconds 80
              [SailInput]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); [SailInput]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero) }
    'move'  { # A move of the mouse, as a real one's (SetCursorPos does not count as input).
              $dx = [uint32]([int]$parts[1] * 65535 / ([SailInput]::GetSystemMetrics(0) - 1))
              $dy = [uint32]([int]$parts[2] * 65535 / ([SailInput]::GetSystemMetrics(1) - 1))
              [SailInput]::mouse_event(0x8001, $dx, $dy, 0, [UIntPtr]::Zero) }
    'rightclick' { [SailInput]::SetCursorPos([int]$parts[1], [int]$parts[2]) | Out-Null; Start-Sleep -Milliseconds 80
              [SailInput]::mouse_event(8, 0, 0, 0, [UIntPtr]::Zero); [SailInput]::mouse_event(16, 0, 0, 0, [UIntPtr]::Zero) }
    'ctrlclick' { [SailInput]::SetCursorPos([int]$parts[1], [int]$parts[2]) | Out-Null; Start-Sleep -Milliseconds 80
              [SailInput]::keybd_event(0x11, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 150
              [SailInput]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); [SailInput]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero)
              Start-Sleep -Milliseconds 150; [SailInput]::keybd_event(0x11, 0, 2, [UIntPtr]::Zero) }
    'scroll' { [SailInput]::SetCursorPos([int]$parts[1], [int]$parts[2]) | Out-Null; Start-Sleep -Milliseconds 80
              [SailInput]::mouse_event(0x0800, 0, 0, [uint32]([int]$parts[3] * 120 -band 0xFFFFFFFF), [UIntPtr]::Zero) }
    'key'   { $keys = $parts[1] -split '\+' | ForEach-Object { if ($names.ContainsKey($_)) { $names[$_] } else { [int][char]$_.ToUpper() } }
              foreach ($k in $keys) { [SailInput]::keybd_event([byte]$k, 0, 0, [UIntPtr]::Zero) }
              [array]::Reverse($keys); foreach ($k in $keys) { [SailInput]::keybd_event([byte]$k, 0, 2, [UIntPtr]::Zero) } }
    'type'  { Add-Type -AssemblyName System.Windows.Forms; [System.Windows.Forms.SendKeys]::SendWait(($parts[1..($parts.Length-1)] -join ' ')) }
    'wait'  { Start-Sleep -Milliseconds ([int]$parts[1]) }
  }
}
