# Only the smoke runner's own AgentDock process may receive WM_CLOSE.
param(
  [Parameter(Mandatory)][int]$ProcessId,
  [Parameter(Mandatory)][long]$StartedAt,
  [Parameter(Mandatory)][ValidateSet("app", "dialog")][string]$Kind
)
$ErrorActionPreference = "Stop"
$owner = Get-Process -Id $ProcessId -ErrorAction Stop
if ($owner.ProcessName -ne 'agentdock-desktop' -or [Math]::Abs(([DateTimeOffset]$owner.StartTime).ToUnixTimeMilliseconds() - $StartedAt) -gt 5000) {
  throw "Unexpected process or creation time"
}
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class SmokeWindow {
    private delegate bool Visit(IntPtr window, IntPtr data);
    [DllImport("user32.dll")] private static extern bool EnumWindows(Visit callback, IntPtr parameter);
    [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr window, out uint pid);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] private static extern int GetClassName(IntPtr window, StringBuilder name, int length);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] private static extern int GetWindowText(IntPtr window, StringBuilder name, int length);
    [DllImport("user32.dll")] private static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] private static extern bool PostMessage(IntPtr window, uint message, IntPtr w, IntPtr l);
    public static bool Close(uint process, bool dialog) {
        bool sent = false;
        EnumWindows(delegate(IntPtr window, IntPtr ignored) {
            uint pid;
            GetWindowThreadProcessId(window, out pid);
            if (pid != process || !IsWindowVisible(window)) return true;
            var name = new StringBuilder(256);
            var title = new StringBuilder(256);
            GetClassName(window, name, 256);
            GetWindowText(window, title, 256);
            if (dialog ? name.ToString() != "#32770" : title.ToString() != "AgentDock") return true;
            sent = PostMessage(window, 0x0010, IntPtr.Zero, IntPtr.Zero);
            return !sent;
        }, IntPtr.Zero);
        return sent;
    }
}
'@
$timer = [Diagnostics.Stopwatch]::StartNew()
while (-not $owner.HasExited -and $timer.Elapsed.TotalSeconds -lt 6) {
  if ([SmokeWindow]::Close($ProcessId, $Kind -eq "dialog")) { exit 0 }
  Start-Sleep -Milliseconds 100
}
throw "Could not locate the smoke test's $Kind window"
