# Draws the promo picture again (all skins in a grid, animated) after a skin or the MFD panel changed:
#   tools\promo\make.ps1            builds, records the real app, writes target\promo\skins.mp4/.gif/.png
#   tools\promo\make.ps1 -Site      and copies the video and its still to site\img
#   tools\promo\make.ps1 -NoRecord  only composes again from the last recording
# Needs Python 3; its packages (with ffmpeg) go to target\promo\venv. The windows (own mock, ScMon and
# five ScCoPilot on ports 2953 and 8753) open on VS Code's screen and close by themselves.
param([switch]$Site, [switch]$NoRecord)
$ErrorActionPreference = "Stop"
$root = (Resolve-Path "$PSScriptRoot\..\..").Path
$out = "$root\target\promo"; $film = "$out\film"; $run = "$out\run"
New-Item -ItemType Directory -Force $film, $run | Out-Null
$ships = @(Get-Content "$PSScriptRoot\ships.txt" -Encoding utf8 | Where-Object { $_ -and $_ -notlike "#*" })
$twice = $ships | Group-Object { ($_ -split "\|")[0] } | Where-Object Count -gt 1
if ($twice) { throw "ships.txt has a skin twice (the recordings are named by it): $($twice.Name -join ', ')" }

if (-not $NoRecord) {
    Push-Location $root
    cargo build --bin ScCoPilot --bin ScMon --bin scmon-mock
    Pop-Location
    if ($LASTEXITCODE) { throw "build failed" }
    Add-Type -AssemblyName System.Windows.Forms
    Add-Type @"
using System; using System.Runtime.InteropServices;
public static class PromoWin {
  delegate bool P(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(P p, IntPtr l);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out R r);
  [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr h, IntPtr a, int x, int y, int w, int t, uint f);
  public struct R { public int l, t, r, b; }
  // Every visible window of these processes that starts outside the screen goes to (x, y).
  public static void Keep(uint[] ids, int left, int right, int x, int y) {
    EnumWindows((h, l) => { uint p; GetWindowThreadProcessId(h, out p);
      if (Array.IndexOf(ids, p) >= 0 && IsWindowVisible(h)) { R r; GetWindowRect(h, out r);
        if (r.l > -30000 && (r.l < left - 20 || r.l >= right)) SetWindowPos(h, IntPtr.Zero, x, y, 0, 0, 0x15); }
      return true; }, IntPtr.Zero);
  }
}
"@
    $code = Get-Process Code -ErrorAction Ignore | Where-Object MainWindowHandle -ne 0 | Select-Object -First 1
    $screen = if ($code) { [Windows.Forms.Screen]::FromHandle($code.MainWindowHandle) } else { [Windows.Forms.Screen]::PrimaryScreen }
    $b = $screen.WorkingArea
    Get-ChildItem $film -File | Remove-Item
    $bin = "$root\target\debug"
    Copy-Item "$bin\ScMon.exe", "$bin\scmon-mock.exe", "$bin\ScCoPilot.exe" $run -Force
    Set-Content "$run\settings.toml" @"
[game]
# Not the installed game: its user.cfg names the real port.
channel = "tech_preview"
port_from_log = false
ports = [2953]
assume_running = true
passphrase = "test words"
[api]
port = 8753
[general]
developer = true
check_updates = false
passphrase_asked = true
[access]
local = "full"
# These warnings are of the mock's own flight, not of the one recorded.
[messages.list]
pull_up = { show = false }
terrain = { show = false }
too_low_terrain = { show = false }
proximity = { show = false }
"@
    $procs = @()
    try {
        # Second 88 of the trip: in the air, everything on, no warnings.
        $procs += Start-Process "$run\scmon-mock.exe" '--port 2953 --scenario area18 --from 88 --passphrase "test words"' -WorkingDirectory $run -WindowStyle Hidden -PassThru
        $procs += Start-Process "$run\ScMon.exe" "--minimized" -WorkingDirectory $run -WindowStyle Minimized -PassThru
        # Five at once, a fifth of the ships each. The crop is the MFD panel in a window of 1262x842.
        $env:SCCOPILOT_FILM = $film; $env:FILM_CROP = "144,60,974,732"
        $n = 5; $each = [math]::Ceiling($ships.Count / $n); $cops = @()
        for ($i = 0; $i -lt $n; $i++) {
            $d = "$run\cop$i"; New-Item -ItemType Directory -Force $d | Out-Null
            Copy-Item "$run\ScCoPilot.exe" $d -Force
            $x = $b.Left + 40 + ($i % 3) * [math]::Max(0, ($b.Width - 1340) / 2); $y = $b.Top + 40 + [math]::Floor($i / 3) * 200
            Set-Content "$d\sccopilot.toml" @"
url = "http://127.0.0.1:8753"
language = "en"
terrain_warning = false
sound = false
zoom = 1.0
window = [$([int]$x).0, $([int]$y).0, 1262.0, 842.0]
page = "mfds"
"@
            $env:FILM_SHIPS = ($ships | Select-Object -Skip ($i * $each) -First $each) -join ";"
            $env:FILM_OFFSET = ($i * 1.7).ToString([Globalization.CultureInfo]::InvariantCulture)
            $cops += Start-Process "$d\ScCoPilot.exe" -WorkingDirectory $d -PassThru -RedirectStandardError "$d\err.txt"
            $null = $cops[-1].Handle  # keeps the exit code readable
            $ids = [uint32[]]@(($procs + $cops).Id)
            [PromoWin]::Keep($ids, $b.Left, $b.Right, $b.Left + 40, $b.Top + 40)
        }
        $sw = [Diagnostics.Stopwatch]::StartNew()
        while (($cops | Where-Object { -not $_.HasExited }) -and $sw.Elapsed.TotalSeconds -lt 90) {
            [PromoWin]::Keep($ids, $b.Left, $b.Right, $b.Left + 40, $b.Top + 40); Start-Sleep -Milliseconds 30
        }
        Get-Content "$run\cop*\err.txt"
        if ($cops | Where-Object { -not $_.HasExited }) { throw "the recording did not finish in 90 s" }
        if ($cops | Where-Object ExitCode -ne 0) { throw "the recording failed" }
        "recorded in $([int]$sw.Elapsed.TotalSeconds) s"
    } finally {
        foreach ($p in $procs + $cops) { if ($p -and -not $p.HasExited) { Stop-Process -Id $p.Id } }
        Remove-Item Env:SCCOPILOT_FILM, Env:FILM_CROP, Env:FILM_SHIPS, Env:FILM_OFFSET -ErrorAction Ignore
    }
}

$py = "$out\venv\Scripts\python.exe"
if (-not (Test-Path $py)) { python -m venv "$out\venv" }
& $py -c "import PIL, numpy, imageio_ffmpeg" 2>$null
if ($LASTEXITCODE) {
    & $py -m pip install -q --disable-pip-version-check pillow numpy imageio-ffmpeg
    if ($LASTEXITCODE) { throw "pip install failed" }
}
& $py "$PSScriptRoot\promo.py" $film $out
if ($LASTEXITCODE) { throw "promo.py failed" }
if ($Site) {
    Copy-Item "$out\skins.mp4" "$root\site\img\copilot-skins.mp4"
    Copy-Item "$out\skins.png" "$root\site\img\copilot-skins.png"
}
Get-ChildItem "$out\skins.*" | ForEach-Object { "$($_.FullName)  $([math]::Round($_.Length / 1MB, 1)) MB" }
