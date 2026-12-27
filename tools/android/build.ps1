# Builds ScCoPilot for Android: target/android/ScCoPilot-<version>.apk (no Gradle, no Java).
#   tools\android\build.ps1                    release APK for phones and tablets (arm64)
#   tools\android\build.ps1 -Abi x86_64 -Dev   debug build for the emulator
# Needs the Android SDK (ANDROID_HOME: platform 34, build-tools 35 or newer, an NDK), a JDK 17, and
# `rustup target add aarch64-linux-android` (x86_64-linux-android for the emulator).
# Signed with the key of ANDROID_KEYSTORE / ANDROID_KEYSTORE_PASSWORD (alias sccopilot), or
# without them with a throwaway key of this computer: Android then refuses to update an app
# signed with another key.
param(
    [ValidateSet("arm64-v8a", "x86_64")][string[]]$Abi = @("arm64-v8a"),
    [string]$Version = "",
    [int]$VersionCode = 1,
    [switch]$Dev,
    # Leaves the APK unsigned (the release signs it apart from the build).
    [switch]$NoSign
)
$ErrorActionPreference = "Stop"
$root = (Resolve-Path "$PSScriptRoot\..\..").Path
$out = Join-Path $root "target/android"
$stage = Join-Path $out "stage"
$sdk = $env:ANDROID_HOME
if (-not $sdk) { throw "ANDROID_HOME is not set" }
function Invoke-Checked([string]$exe, [string[]]$with) {
    & $exe @with
    if ($LASTEXITCODE) { throw "$([IO.Path]::GetFileName($exe)) failed ($LASTEXITCODE)" }
}
$exe = if ($IsWindows) { ".exe" } else { "" }
$bat = if ($IsWindows) { ".bat" } else { "" }
$cmd = if ($IsWindows) { ".cmd" } else { "" }
$hostTag = if ($IsWindows) { "windows-x86_64" } elseif ($IsMacOS) { "darwin-x86_64" } else { "linux-x86_64" }
$tools = (Get-ChildItem (Join-Path $sdk "build-tools") -Directory | Where-Object Name -match "^[\d.]+$" |
    Sort-Object { [version]$_.Name } | Select-Object -Last 1).FullName
$platform = Join-Path $sdk "platforms/android-34/android.jar"
$ndk = Get-ChildItem (Join-Path $sdk "ndk") -Directory | Sort-Object { [version]$_.Name } | Select-Object -Last 1
if (-not $ndk) { throw "no NDK in $sdk/ndk" }
$llvm = Join-Path $ndk.FullName "toolchains/llvm/prebuilt/$hostTag/bin"
if (-not $Version) { $Version = "0.0.0-dev" }

if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
New-Item -ItemType Directory -Force $stage | Out-Null

# Android 8 (API 26) and newer.
$api = 26
$targets = @{ "arm64-v8a" = "aarch64-linux-android"; "x86_64" = "x86_64-linux-android" }
$env:ANDROID_NDK_HOME = $ndk.FullName
$env:SCMON_VERSION = $Version
foreach ($a in $Abi) {
    $t = $targets[$a]
    $clang = Join-Path $llvm "$t$api-clang$cmd"
    $low = $t.Replace("-", "_")
    Set-Item "env:CC_$low" $clang
    Set-Item "env:AR_$low" (Join-Path $llvm "llvm-ar$exe")
    Set-Item "env:CARGO_TARGET_$($low.ToUpper())_LINKER" $clang
    # 16 KB pages: devices from Android 15 on may have them.
    Set-Item "env:CARGO_TARGET_$($low.ToUpper())_RUSTFLAGS" "-Clink-arg=-Wl,-z,max-page-size=16384"
    $build = @("rustc", "-p", "sccopilot", "--lib", "--crate-type", "cdylib", "--target", $t,
        "--target-dir", (Join-Path $out "cargo"), "--manifest-path", (Join-Path $root "Cargo.toml"))
    if (-not $Dev) { $build += "--release" }
    Invoke-Checked "cargo" $build
    $profileDir = if ($Dev) { "debug" } else { "release" }
    New-Item -ItemType Directory -Force "$stage/lib/$a" | Out-Null
    $so = "$stage/lib/$a/libsccopilot.so"
    Copy-Item "$out/cargo/$t/$profileDir/libsccopilot.so" $so
    if ($Dev) { Invoke-Checked (Join-Path $llvm "llvm-strip$exe") @("--strip-debug", $so) }
}

$link = @("link", "-o", "$stage/base.apk", "-I", $platform, "--manifest", "$PSScriptRoot/AndroidManifest.xml",
    "--min-sdk-version", "$api", "--target-sdk-version", "34",
    "--version-code", "$VersionCode", "--version-name", $Version)
if ($Dev) { $link += "--debug-mode" }
Invoke-Checked (Join-Path $tools "aapt2$exe") @("compile", "--dir", "$PSScriptRoot/res", "-o", "$stage/res.zip")
Invoke-Checked (Join-Path $tools "aapt2$exe") ($link + "$stage/res.zip")

# The libraries go in uncompressed (the system maps them straight from the APK).
Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
$zip = [IO.Compression.ZipFile]::Open("$stage/base.apk", "Update")
try {
    foreach ($a in $Abi) {
        [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip,
            "$stage/lib/$a/libsccopilot.so", "lib/$a/libsccopilot.so", "NoCompression")
    }
} finally { $zip.Dispose() }
$apk = Join-Path $out "ScCoPilot-$Version.apk"
Invoke-Checked (Join-Path $tools "zipalign$exe") @("-f", "-P", "16", "4", "$stage/base.apk", $apk)

if ($NoSign) { Write-Host "$apk (unsigned)"; return }

$store = $env:ANDROID_KEYSTORE; $alias = "sccopilot"
if ($store) {
    if (-not $env:ANDROID_KEYSTORE_PASSWORD) { throw "ANDROID_KEYSTORE_PASSWORD is not set" }
} else {
    $store = Join-Path $out "debug.keystore"
    $env:ANDROID_KEYSTORE_PASSWORD = "android"
    if (-not (Test-Path $store)) {
        Invoke-Checked "keytool" @("-genkeypair", "-keystore", $store, "-storepass", "android",
            "-alias", $alias, "-keyalg", "RSA", "-keysize", "2048", "-validity", "10000",
            "-dname", "CN=ScCoPilot debug")
    }
    $debugKey = $true
}
try {
    Invoke-Checked (Join-Path $tools "apksigner$bat") @("sign", "--ks", $store, "--ks-key-alias", $alias,
        "--ks-pass", "env:ANDROID_KEYSTORE_PASSWORD", $apk)
} finally { if ($debugKey) { Remove-Item env:ANDROID_KEYSTORE_PASSWORD } }
Write-Host "$apk ($([math]::Round((Get-Item $apk).Length / 1MB, 1)) MB)"
