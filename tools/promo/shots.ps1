# Takes the website's pictures again (site\img\copilot-*.png, scmon-*.png) from the real apps:
#   tools\promo\shots.ps1            into target\promo\shots
#   tools\promo\shots.ps1 -Site      and copies them to site\img
#   tools\promo\shots.ps1 -Only 3    only this set ($sets; 3 = the pictures of ScMon)
# The windows (own mock, ScMon and ScCoPilot, ports 2961-2964 and 8761-8764) open on VS Code's screen, one
# set after the other (a debug ScMon runs only once); about six minutes. The phone's picture (copilot-phone.png) comes from the emulator.
param([switch]$Site, [int[]]$Only = 0..3)
$ErrorActionPreference = "Stop"
$root = (Resolve-Path "$PSScriptRoot\..\..").Path
$out = "$root\target\promo\shots"; $bin = "$root\target\debug"
New-Item -ItemType Directory -Force $out | Out-Null
Push-Location $root
cargo build --bin ScCoPilot --bin ScMon --bin scmon-mock
Pop-Location
if ($LASTEXITCODE) { throw "build failed" }
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class ShotWin {
  delegate bool P(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(P p, IntPtr l);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out R r);
  [DllImport("user32.dll")] static extern bool GetClientRect(IntPtr h, out R r);
  [DllImport("user32.dll")] static extern bool ClientToScreen(IntPtr h, ref R r);
  [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr h, IntPtr a, int x, int y, int w, int t, uint f);
  public struct R { public int l, t, r, b; }
  // Every visible window of these processes that starts outside the screen goes to (x, y).
  public static void Keep(uint[] ids, int left, int right, int x, int y) {
    EnumWindows((h, l) => { uint p; GetWindowThreadProcessId(h, out p);
      if (Array.IndexOf(ids, p) >= 0 && IsWindowVisible(h)) { R r; GetWindowRect(h, out r);
        if (r.l > -30000 && (r.l < left - 20 || r.l >= right)) SetWindowPos(h, IntPtr.Zero, x, y, 0, 0, 0x15); }
      return true; }, IntPtr.Zero);
  }
  // The window's content (w x t), on top of all others at (x, y): where it is on the screen.
  public static int[] Place(uint id, int x, int y, int w, int t) {
    int[] at = null;
    EnumWindows((h, l) => { uint p; GetWindowThreadProcessId(h, out p); R r, c;
      if (p != id || !IsWindowVisible(h)) return true;
      GetWindowRect(h, out r); GetClientRect(h, out c);
      if (c.r < 100) return true;
      SetWindowPos(h, new IntPtr(-1), x, y, w + r.r - r.l - c.r, t + r.b - r.t - c.b, 0x10);
      R o = new R(); ClientToScreen(h, ref o); at = new[] { o.l, o.t }; return true; }, IntPtr.Zero);
    return at;
  }
}
"@
$code = Get-Process Code -ErrorAction Ignore | Where-Object MainWindowHandle -ne 0 | Select-Object -First 1
$screen = if ($code) { [Windows.Forms.Screen]::FromHandle($code.MainWindowHandle) } else { [Windows.Forms.Screen]::PrimaryScreen }
$b = $screen.WorkingArea

# Seconds after the first telemetry | file | screen | pages of the MFDs. The trip begins at second 88.
$sets = @(
    @{ mock = "--scenario area18 --from 88 --hull 1"; shots = @(
        "9|copilot-flight.png|mfds|navigation,status"
        "39|copilot-mfd.png|mfds|navigation,status"
        "44|copilot-ship.png|mfds|weapons,ship"
        "88|copilot-ground.png|mfds|navigation,status"
        "124|copilot-onfoot.png|mfds|navigation,status") },
    @{ mock = "--space --hull 1"; weapons = $true; shots = @("12|copilot-weapons.png|mfds|navigation,weapons") },
    @{ mock = "--scenario onfoot --shards 45"; shots = @(
        "10|copilot-interaction.png|interaction|"
        "128|copilot-telemetry.png|telemetry|") },
    @{ mock = "--scenario area18 --from 100 --hull 1" }
)
$procs = @(); $cops = @()
function Start-Set($i, $set) {
    $d = "$root\target\promo\shots\run$i"; New-Item -ItemType Directory -Force "$d\cop" | Out-Null
    Copy-Item "$bin\ScMon.exe", "$bin\scmon-mock.exe" $d -Force; Copy-Item "$bin\ScCoPilot.exe" "$d\cop" -Force
    Remove-Item "$d\shards.json" -ErrorAction Ignore
    Set-Content "$d\settings.toml" @"
[game]
# Not the installed game: its user.cfg names the real port.
channel = "tech_preview"
port_from_log = false
ports = [$(2961 + $i)]
assume_running = true
passphrase = "test words"
[api]
port = $(8761 + $i)
[general]
language = "en"
developer = true
check_updates = false
passphrase_asked = true
[access]
local = "full"
"@
    Set-Content "$d\cop\sccopilot.toml" @"
url = "http://127.0.0.1:$(8761 + $i)"
language = "en"
sound = false
zoom = 1.0
window = [$($b.Left + 40 + 60 * $i).0, $($b.Top + 40 + 40 * $i).0, 1256.0, 1008.0]
page = "mfds"
"@
    $script:procs += Start-Process "$d\scmon-mock.exe" "--port $(2961 + $i) --passphrase `"test words`" $($set.mock)" -WorkingDirectory $d -WindowStyle Hidden -PassThru
    if ($set.shots) {
        $script:procs += Start-Process "$d\ScMon.exe" "--headless" -WorkingDirectory $d -WindowStyle Hidden -PassThru
        $env:SCCOPILOT_SHOTS = $set.shots -join ";"
        $c = Start-Process "$d\cop\ScCoPilot.exe" -WorkingDirectory $out -PassThru; $null = $c.Handle
        $script:cops += $c; $env:SCCOPILOT_SHOTS = $null
    }
    $d
}
function Move-Home { [ShotWin]::Keep([uint32[]]@(($procs + $cops).Id), $b.Left, $b.Right, $b.Left + 40, $b.Top + 40) }
# ScMon's own window with one of its pages; the title bar is left out.
function Save-Window($d, $page, $file, $w, $h) {
    $env:SCMON_PAGE = $page; $p = Start-Process "$d\ScMon.exe" -WorkingDirectory $d -PassThru; $env:SCMON_PAGE = $null
    $script:procs += $p
    for ($k = 0; $k -lt 250; $k++) { $at = [ShotWin]::Place($p.Id, $b.Left + 1500, $b.Top + 60, $w, $h); Start-Sleep -Milliseconds 20 }
    Start-Sleep 3
    $at = [ShotWin]::Place($p.Id, $b.Left + 1500, $b.Top + 60, $w, $h)
    $pic = New-Object Drawing.Bitmap $w, $h; $g = [Drawing.Graphics]::FromImage($pic)
    $g.CopyFromScreen($at[0], $at[1], 0, 0, $pic.Size); $pic.Save("$out\$file"); $g.Dispose(); $pic.Dispose()
    Stop-Process -Id $p.Id; $p.WaitForExit()
}
try {
    foreach ($i in $Only) {
        $d = Start-Set $i $sets[$i]
        if (-not $sets[$i].shots) {
            Copy-Item "$bin\ScCoPilot.exe" $d -Force # Next to ScMon: its button is on.
            Save-Window $d "status" "scmon-settings.png" 742 640
            Save-Window $d "messages" "scmon-messages.png" 800 960
        }
        $sw = [Diagnostics.Stopwatch]::StartNew(); $patched = $false
        while (($cops | Where-Object { -not $_.HasExited }) -and $sw.Elapsed.TotalSeconds -lt 200) {
            Move-Home; Start-Sleep -Milliseconds 50
            if ($sets[$i].weapons -and -not $patched -and $sw.Elapsed.TotalSeconds -gt 6) {
                $patched = $true
                Invoke-RestMethod "http://127.0.0.1:$(8761 + $i)/api/v1/vehicle/power" -Method Patch -Body '{"weapons": true}' -ContentType "application/json" | Out-Null
            }
        }
        if ($cops | Where-Object { -not $_.HasExited }) { throw "not all pictures of set $i were taken" }
        foreach ($p in $procs) { if (-not $p.HasExited) { Stop-Process -Id $p.Id; $p.WaitForExit() } }
        $procs = @(); $cops = @()
    }
} finally {
    foreach ($p in $procs + $cops) { if ($p -and -not $p.HasExited) { Stop-Process -Id $p.Id } }
    Remove-Item Env:SCCOPILOT_SHOTS, Env:SCMON_PAGE -ErrorAction Ignore
}
if ($Site) { Copy-Item "$out\*.png" "$root\site\img" }
Get-ChildItem "$out\*.png" | ForEach-Object { "$($_.Name)  $([int]($_.Length / 1KB)) KB" }
