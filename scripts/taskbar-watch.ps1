# Prints every window that gains or loses a taskbar button, with its program.
# Run it, hover the taskbar until the icons move, then press Ctrl+C.
Add-Type @"
using System;
using System.Text;
using System.Collections.Generic;
using System.Runtime.InteropServices;
public static class TB {
  delegate bool EnumProc(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc f, IntPtr l);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] static extern IntPtr GetWindow(IntPtr h, uint cmd);
  [DllImport("user32.dll", EntryPoint="GetWindowLongPtrW")] static extern IntPtr GetLong(IntPtr h, int i);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  // Rough rule Explorer uses: visible, unowned, not a tool window (or forced by APPWINDOW).
  public static Dictionary<long,string> Buttons() {
    var d = new Dictionary<long,string>();
    EnumWindows((h, l) => {
      if (!IsWindowVisible(h)) return true;
      long ex = GetLong(h, -20).ToInt64();
      bool app = (ex & 0x40000) != 0, tool = (ex & 0x80) != 0;
      if (!app && (tool || GetWindow(h, 4) != IntPtr.Zero)) return true;
      var s = new StringBuilder(128); GetWindowText(h, s, 128);
      if (s.Length == 0) return true;
      d[h.ToInt64()] = s.ToString();
      return true;
    }, IntPtr.Zero);
    return d;
  }
}
"@
function Get-Owner([long]$h) { $p = 0; [void][TB]::GetWindowThreadProcessId([IntPtr]$h, [ref]$p); (Get-Process -Id $p -ErrorAction SilentlyContinue).ProcessName }
$before = [TB]::Buttons()
"Watching taskbar buttons... hover the taskbar now. Ctrl+C to stop."
while ($true) {
  Start-Sleep -Milliseconds 100
  $now = [TB]::Buttons()
  foreach ($k in $now.Keys)    { if (-not $before.ContainsKey($k)) { "{0:HH:mm:ss.fff} + [{1}] {2}" -f (Get-Date), (Get-Owner $k), $now[$k] } }
  foreach ($k in $before.Keys) { if (-not $now.ContainsKey($k))    { "{0:HH:mm:ss.fff} - [{1}] {2}" -f (Get-Date), (Get-Owner $k), $before[$k] } }
  $before = $now
}
