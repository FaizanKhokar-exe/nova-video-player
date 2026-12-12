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
$rel = Invoke-RestMethod "https://api.github.com/repos/shinchiro/mpv-winbuild-cmake/releases/latest" -Headers $headers
$asset = $rel.assets | Where-Object { $_.name -match '^mpv-dev-lgpl-x86_64-(?!v3).*\.7z$' } | Select-Object -First 1
if (-not $asset) { throw "Could not find an mpv-dev-lgpl-x86_64 asset in the latest release." }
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
