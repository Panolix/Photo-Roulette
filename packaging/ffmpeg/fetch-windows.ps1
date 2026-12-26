$ErrorActionPreference = "Stop"

$version = "9.1"
$releaseTag = "latest"
$asset = "ffmpeg-n9.1-latest-win64-lgpl-shared-9.1.zip"
$apiUrl = "https://api.github.com/repos/BtbN/FFmpeg-Builds/releases/tags/$releaseTag"
$dest = Join-Path $PSScriptRoot "..\windows\ffmpeg"

# BtbN rebuilds its rolling "latest" release daily under stable asset names,
# while the dated autobuild releases are pruned after about ten days. Resolve
# the asset URL and its SHA-256 digest from the GitHub API at fetch time so the
# pinned asset name keeps working after daily rebuilds.
$headers = @{
    "Accept" = "application/vnd.github+json"
    "User-Agent" = "photo-roulette-fetch"
}
$token = $env:GITHUB_TOKEN
if (-not $token) { $token = $env:GH_TOKEN }
if ($token) { $headers["Authorization"] = "Bearer $token" }

$tempBase = $env:RUNNER_TEMP
if ([string]::IsNullOrWhiteSpace($tempBase)) { $tempBase = [System.IO.Path]::GetTempPath() }
$tmp = Join-Path $tempBase "photo-roulette-ffmpeg"
$zip = Join-Path $tmp "ffmpeg.zip"

if (Test-Path $tmp) { Remove-Item -Recurse -Force $tmp }
New-Item -ItemType Directory -Path $tmp | Out-Null

$release = Invoke-RestMethod -Uri $apiUrl -Headers $headers
$item = $release.assets | Where-Object { $_.name -eq $asset } | Select-Object -First 1
if (-not $item) { throw "Asset $asset was not found in $apiUrl." }
if (-not $item.digest -or -not $item.digest.StartsWith("sha256:")) {
    throw "GitHub did not report a SHA-256 digest for ${asset}: '$($item.digest)'"
}
$expected = $item.digest.Substring(7).ToLowerInvariant()
if ($expected -notmatch '^[0-9a-f]{64}$') {
    throw "Unexpected SHA-256 digest for ${asset}: '$($item.digest)'"
}
$url = $item.browser_download_url
$updated = $item.updated_at

Invoke-WebRequest -Uri $url -OutFile $zip -Headers @{ "User-Agent" = "photo-roulette-fetch" } -UseBasicParsing
$actual = (Get-FileHash -Algorithm SHA256 $zip).Hash.ToLowerInvariant()
if ($actual -ne $expected) {
    throw "ffmpeg checksum mismatch: expected $expected, got $actual"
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
$updatedText = if ($updated) { $updated } else { "unknown" }
@"
FFmpeg $version (LGPL shared build)
Built by BtbN/FFmpeg-Builds: https://github.com/BtbN/FFmpeg-Builds
Release: $releaseTag (rolling build; asset last updated $updatedText)
Asset: $asset
Source: https://ffmpeg.org/releases/ffmpeg-$version.tar.xz
Download: $url
SHA-256: $expected

The binary is redistributed unmodified. See LICENSE.txt (LGPL) and
https://ffmpeg.org/ for the corresponding source.
"@ | Set-Content -Path (Join-Path $dest "SOURCE.txt") -Encoding UTF8

& (Join-Path $dest "ffmpeg.exe") -version | Select-Object -First 1
