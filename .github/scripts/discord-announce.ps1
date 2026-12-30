# Posts a release to Discord through a channel webhook.
# Final releases use the DISCORD_WEBHOOK secret, pre-releases (alpha builds from dev)
# DISCORD_WEBHOOK_ALPHA. Without the matching secret nothing is posted.
param(
    [Parameter(Mandatory)] [string] $Version,
    [Parameter(Mandatory)] [string] $Repo,
    [string] $Sha = "main",
    [switch] $Prerelease,
    # The release whose APK is the newest, if the Android app did not change in this one.
    [string] $ApkTag
)

$webhook = if ($Prerelease) { $env:DISCORD_WEBHOOK_ALPHA } else { $env:DISCORD_WEBHOOK }
if (-not $webhook) {
    $name = if ($Prerelease) { "DISCORD_WEBHOOK_ALPHA" } else { "DISCORD_WEBHOOK" }
    Write-Host "No $name secret: not announcing $Version on Discord."
    exit 0
}

$page = "https://github.com/$Repo/releases/tag/v$Version"
$download = "https://github.com/$Repo/releases/download/v$Version"
$title = if ($Prerelease) { "SC Monitor $Version (alpha build)" } else { "SC Monitor $Version" }
$lines = @(
    $(if ($Prerelease) { "A new test build is out." } else { "A new release is out." }),
    "",
    "**Installer:** [ScMon-$Version-setup.exe]($download/ScMon-$Version-setup.exe)",
    "**Portable:** [ScMon-$Version-portable.zip]($download/ScMon-$Version-portable.zip)",
    "**Linux:** [ScMon-$Version-x86_64.AppImage]($download/ScMon-$Version-x86_64.AppImage)",
    $(if ($ApkTag -and $ApkTag -ne "v$Version") {
            "**Android (SC Co-Pilot):** no change since $($ApkTag.TrimStart('v')): [ScCoPilot.apk](https://github.com/$Repo/releases/download/$ApkTag/ScCoPilot.apk)"
        }
        else { "**Android (SC Co-Pilot):** [ScCoPilot.apk]($download/ScCoPilot.apk)" }),
    "",
    "[What's new]($page)"
)
$body = @{
    username   = "SC Monitor"
    avatar_url = "https://raw.githubusercontent.com/$Repo/$Sha/assets/icon/emblem.png"
    embeds     = @(@{
        title       = $title
        url         = $page
        description = ($lines -join "`n")
        # The RSI launcher accent; alpha builds in amber.
        color       = $(if ($Prerelease) { 0xE6A23C } else { 0x4FA3E0 })
        thumbnail   = @{ url = "https://raw.githubusercontent.com/$Repo/$Sha/assets/icon/emblem.png" }
    })
}
$json = $body | ConvertTo-Json -Depth 6
Invoke-RestMethod -Method Post -Uri $webhook -ContentType "application/json; charset=utf-8" -Body ([System.Text.Encoding]::UTF8.GetBytes($json)) | Out-Null
Write-Host "Announced $title on Discord."
