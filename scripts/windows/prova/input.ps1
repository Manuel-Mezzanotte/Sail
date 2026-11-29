# Clicks and keys for Sail's trial run, in the desktop's session:
# each line of C:\src\prova\input.txt is "click x y", "ctrlclick x y",
# "key ctrl+t", "type text" or "wait ms".
Add-Type @'
using System; using System.Runtime.InteropServices;
public class SailInput {
  [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr v);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, uint dx, uint dy, uint d, UIntPtr e);
  [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr e);
}
'@
[SailInput]::SetProcessDpiAwarenessContext([IntPtr]-4) | Out-Null
$names = @{ ctrl = 0x11; shift = 0x10; alt = 0x12; enter = 0x0D; esc = 0x1B; tab = 0x09 }
foreach ($line in Get-Content C:\src\prova\input.txt) {
  $parts = $line.Trim() -split '\s+'
  switch ($parts[0]) {
    'click' { [SailInput]::SetCursorPos([int]$parts[1], [int]$parts[2]) | Out-Null; Start-Sleep -Milliseconds 80
              [SailInput]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); [SailInput]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero) }
    'ctrlclick' { [SailInput]::SetCursorPos([int]$parts[1], [int]$parts[2]) | Out-Null; Start-Sleep -Milliseconds 80
              [SailInput]::keybd_event(0x11, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 150
              [SailInput]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); [SailInput]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero)
              Start-Sleep -Milliseconds 150; [SailInput]::keybd_event(0x11, 0, 2, [UIntPtr]::Zero) }
    'key'   { $keys = $parts[1] -split '\+' | ForEach-Object { if ($names.ContainsKey($_)) { $names[$_] } else { [int][char]$_.ToUpper() } }
              foreach ($k in $keys) { [SailInput]::keybd_event([byte]$k, 0, 0, [UIntPtr]::Zero) }
              [array]::Reverse($keys); foreach ($k in $keys) { [SailInput]::keybd_event([byte]$k, 0, 2, [UIntPtr]::Zero) } }
    'type'  { Add-Type -AssemblyName System.Windows.Forms; [System.Windows.Forms.SendKeys]::SendWait(($parts[1..($parts.Length-1)] -join ' ')) }
    'wait'  { Start-Sleep -Milliseconds ([int]$parts[1]) }
  }
}
