# CI smoke test for the Windows build: start water.exe, ask it to open its
# settings, report its windows, the files it wrote and its log, take a screenshot.
$exe = "target\release\water.exe"
$app = Start-Process $exe -PassThru
Start-Sleep 8
# A second launch asks the first to open its settings window.
Start-Process $exe | Out-Null
Start-Sleep 12
# Titles of the visible top-level windows of water.exe.
Add-Type @"
using System; using System.Text; using System.Runtime.InteropServices; using System.Collections.Generic;
public class Win {
  public delegate bool Cb(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(Cb cb, IntPtr l);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  public static List<string> Of(uint pid) {
    var r = new List<string>();
    EnumWindows((h, l) => { uint p; GetWindowThreadProcessId(h, out p);
      if (p == pid && IsWindowVisible(h)) { var sb = new StringBuilder(256); GetWindowText(h, sb, 256); r.Add(sb.ToString()); }
      return true; }, IntPtr.Zero);
    return r;
  }
}
"@
Write-Host "visible windows of water.exe:"
[Win]::Of([uint32]$app.Id) | ForEach-Object { Write-Host "  [$_]" }
(New-Object -ComObject Shell.Application).MinimizeAll()
Start-Sleep 3
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
$bounds = [System.Windows.Forms.SystemInformation]::VirtualScreen
$bmp = New-Object System.Drawing.Bitmap $bounds.Width, $bounds.Height
[System.Drawing.Graphics]::FromImage($bmp).CopyFromScreen($bounds.Location, [System.Drawing.Point]::Empty, $bounds.Size)
New-Item -ItemType Directory -Force dist | Out-Null
$bmp.Save("dist\settings-screen.png")
$alive = -not $app.HasExited
$dir = Join-Path $env:APPDATA "water"
Get-ChildItem $dir | Format-Table Name, Length
if (Test-Path "$dir\water.log") { Write-Host "--- water.log"; Get-Content "$dir\water.log" }
Stop-Process -Id $app.Id -ErrorAction SilentlyContinue
if (-not $alive) { throw "water.exe exited on its own" }
