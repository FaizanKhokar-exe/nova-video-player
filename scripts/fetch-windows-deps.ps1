<#
 Downloads the LGPL builds of libmpv and FFmpeg that Nova bundles, into src-tauri/lib and src-tauri/bin.
 Run from the repository root in PowerShell:   .\scripts\fetch-windows-deps.ps1
 Sources (both publish LGPL-only builds; Nova never bundles GPL builds):
   libmpv : https://github.com/shinchiro/mpv-winbuild-cmake/releases   (asset "mpv-dev-lgpl-x86_64-*", not the v3 variant)
   FFmpeg : https://github.com/BtbN/FFmpeg-Builds/releases             (asset "ffmpeg-master-latest-win64-lgpl.zip")
#>
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$tmp = Join-Path $env:TEMP "nova-deps"
New-Item -ItemType Directory -Force $tmp, "$root\src-tauri\lib", "$root\src-tauri\bin" | Out-Null

Write-Host "== libmpv (LGPL) =="
$headers = @{ "User-Agent" = "nova-video-build" }
if ($env:GITHUB_TOKEN) { $headers["Authorization"] = "Bearer $env:GITHUB_TOKEN" }
# Look through the most recent releases of each source until an LGPL libmpv dev archive is found.
# GPL builds (plain "mpv-dev-x86_64-*") are never used as a fallback.
$sources = @("shinchiro/mpv-winbuild-cmake", "zhongfly/mpv-winbuild")
$asset = $null
$seen = @()
foreach ($repo in $sources) {
  try {
    $releases = Invoke-RestMethod "https://api.github.com/repos/$repo/releases?per_page=15" -Headers $headers
  } catch { Write-Host "Could not list releases of ${repo}: $($_.Exception.Message)"; continue }
  foreach ($rel in $releases) {
    $names = @($rel.assets | ForEach-Object { $_.name })
    $seen += "$repo $($rel.tag_name): " + (($names | Where-Object { $_ -match 'mpv' }) -join ", ")
    $asset = $rel.assets | Where-Object { $_.name -match '^mpv-dev-lgpl-x86_64-(?!v3).*\.7z$' } | Select-Object -First 1
    if ($asset) { break }
  }
  if ($asset) { break }
}
if (-not $asset) {
  Write-Host "Assets seen (for debugging):"; $seen | ForEach-Object { Write-Host "  $_" }
  throw "Could not find an mpv-dev-lgpl-x86_64 asset in the recent releases."
}
Write-Host "Downloading $($asset.name)"
$mpv7z = Join-Path $tmp $asset.name
Invoke-WebRequest $asset.browser_download_url -OutFile $mpv7z
$mpvOut = Join-Path $tmp "mpv"
Remove-Item $mpvOut -Recurse -Force -ErrorAction SilentlyContinue
& 7z x $mpv7z "-o$mpvOut" -y | Out-Null
$dll = Get-ChildItem $mpvOut -Recurse -Filter "libmpv-2.dll" | Select-Object -First 1
if (-not $dll) { throw "libmpv-2.dll not found inside $($asset.name)" }
Copy-Item $dll.FullName "$root\src-tauri\lib\libmpv-2.dll" -Force
"$($asset.name)" | Set-Content "$root\src-tauri\lib\libmpv.version.txt"

Write-Host "== FFmpeg (LGPL) =="
$ffzip = Join-Path $tmp "ffmpeg-lgpl.zip"
Invoke-WebRequest "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-lgpl.zip" -OutFile $ffzip
$ffOut = Join-Path $tmp "ffmpeg"
Remove-Item $ffOut -Recurse -Force -ErrorAction SilentlyContinue
Expand-Archive $ffzip $ffOut -Force
foreach ($exe in "ffmpeg.exe", "ffprobe.exe") {
  $f = Get-ChildItem $ffOut -Recurse -Filter $exe | Select-Object -First 1
  if (-not $f) { throw "$exe not found in FFmpeg archive" }
  Copy-Item $f.FullName "$root\src-tauri\bin\$exe" -Force
}
Write-Host "Done. libmpv-2.dll -> src-tauri\lib, ffmpeg.exe/ffprobe.exe -> src-tauri\bin"
