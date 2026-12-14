$ErrorActionPreference = "Stop"

$version = "9.1"
$releaseTag = "autobuild-2026-12-13-12-49"
$asset = "ffmpeg-n9.1-34-g0cad0744d7-win64-lgpl-shared-9.1.zip"
$url = "https://github.com/BtbN/FFmpeg-Builds/releases/download/${releaseTag}/${asset}"
$sha256 = "f22a18f6978160bfbfa0f0ba25670155ad5a7ba00a6cbbdbee052fd489d7df48"
$dest = Join-Path $PSScriptRoot "..\windows\ffmpeg"
$tmp = Join-Path $env:RUNNER_TEMP "photo-roulette-ffmpeg"
$zip = Join-Path $tmp "ffmpeg.zip"

if (Test-Path $tmp) { Remove-Item -Recurse -Force $tmp }
New-Item -ItemType Directory -Path $tmp | Out-Null

Invoke-WebRequest -Uri $url -OutFile $zip
$actual = (Get-FileHash -Algorithm SHA256 $zip).Hash.ToLowerInvariant()
if ($actual -ne $sha256) {
    throw "ffmpeg checksum mismatch: expected $sha256, got $actual"
}
Expand-Archive -Path $zip -DestinationPath $tmp
$root = Get-ChildItem -Path $tmp -Directory | Where-Object { $_.Name -like "ffmpeg-*" } | Select-Object -First 1
if (-not $root) { throw "Could not find the extracted ffmpeg build." }

if (Test-Path $dest) { Remove-Item -Recurse -Force $dest }
New-Item -ItemType Directory -Path $dest | Out-Null

Copy-Item (Join-Path $root.FullName "bin\ffmpeg.exe") $dest
Copy-Item (Join-Path $root.FullName "bin\ffprobe.exe") $dest
Copy-Item (Join-Path $root.FullName "bin\*.dll") $dest
Copy-Item (Join-Path $root.FullName "LICENSE.txt") (Join-Path $dest "LICENSE.txt")
@"
FFmpeg $version (LGPL shared build)
Built by BtbN/FFmpeg-Builds: https://github.com/BtbN/FFmpeg-Builds
Release: $releaseTag
Source: https://ffmpeg.org/releases/ffmpeg-$version.tar.xz
Download: $url
SHA-256: $sha256

The binary is redistributed unmodified. See LICENSE.txt (LGPL) and
https://ffmpeg.org/ for the corresponding source.
"@ | Set-Content -Path (Join-Path $dest "SOURCE.txt") -Encoding UTF8

& (Join-Path $dest "ffmpeg.exe") -version | Select-Object -First 1
