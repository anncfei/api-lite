param(
  [switch]$SkipBuild
)

$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $PSScriptRoot
Set-Location $Root

$Utf8 = New-Object System.Text.UTF8Encoding($false)
$ConfPath = Join-Path $Root "src-tauri\tauri.conf.json"
$Conf = [IO.File]::ReadAllText($ConfPath, [Text.Encoding]::UTF8) | ConvertFrom-Json
$Version = [string]$Conf.version
if (-not $Version) { throw "tauri.conf.json is missing version" }

$Repo = if ($env:APILITE_REPO) { $env:APILITE_REPO } else { "anncfei/api-lite" }
$Tag = "v$Version"
$GitHubBaseUrl = "https://github.com/$Repo/releases/download/$Tag"
$ExpectedEndpoint = "https://github.com/$Repo/releases/latest/download/latest.json"

if (-not $SkipBuild) {
  $Configured = @($Conf.plugins.updater.endpoints)[0]
  if ($Configured -ne $ExpectedEndpoint) {
    throw "tauri.conf.json 的 updater.endpoints 必须是 $ExpectedEndpoint（当前：$Configured）"
  }
}

if (-not $SkipBuild) {
  Write-Host "==> Building ApiLite $Version" -ForegroundColor Cyan
  & powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $PSScriptRoot "build.ps1")
  if ($LASTEXITCODE -ne 0) { throw "Build failed with exit code $LASTEXITCODE" }
}

$Bundle = Join-Path $Root "src-tauri\target\release\bundle\nsis"
$Installer = Get-ChildItem $Bundle -Filter "*_${Version}_x64-setup.exe" -ErrorAction SilentlyContinue |
  Sort-Object LastWriteTime -Descending | Select-Object -First 1
if (-not $Installer) {
  Get-ChildItem $Bundle -Filter "*setup.exe" -ErrorAction SilentlyContinue | ForEach-Object { Write-Host "candidate: $($_.FullName)" }
  throw "No NSIS installer for version ${Version} in $Bundle"
}
$SignaturePath = "$($Installer.FullName).sig"
if (-not (Test-Path $SignaturePath)) { throw "Missing updater signature: $SignaturePath" }

$Feed = Join-Path $Root "release\feed"
$Archive = Join-Path $Root "release\archive"
New-Item -ItemType Directory -Force -Path $Feed, $Archive | Out-Null

$FileName = $Installer.Name
$Signature = [IO.File]::ReadAllText($SignaturePath, [Text.Encoding]::UTF8).Trim()
if (-not $Signature) { throw "Signature file is empty: $SignaturePath" }

$BaseUrl = $env:APILITE_UPDATE_BASE_URL
if (-not $BaseUrl) { $BaseUrl = $GitHubBaseUrl }
$BaseUrl = $BaseUrl.TrimEnd("/")
$Url = "$BaseUrl/$FileName"
$PubDate = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ")

$Notes = "ApiLite $Version"
$ChangeLog = Join-Path $Root "CHANGELOG.md"
if (Test-Path $ChangeLog) {
  $text = [IO.File]::ReadAllText($ChangeLog, [Text.Encoding]::UTF8)
  $pattern = "(?ms)^##\s*\[?v?$([regex]::Escape($Version))\]?[^\r\n]*\r?\n(.*?)(?=^##\s|\z)"
  $match = [regex]::Match($text, $pattern)
  if ($match.Success -and $match.Groups[1].Value.Trim()) {
    $Notes = $match.Groups[1].Value.Trim()
  }
}

$Stream = [IO.File]::OpenRead($Installer.FullName)
try {
  $Sha = [Security.Cryptography.SHA256]::Create()
  $Hash = ([BitConverter]::ToString($Sha.ComputeHash($Stream))).Replace("-", "").ToLowerInvariant()
} finally {
  $Stream.Dispose()
  if ($Sha) { $Sha.Dispose() }
}

$CliSource = Join-Path $Root "src-tauri\target\release\apilite-cli.exe"
$CliHash = $null
if (Test-Path $CliSource) {
  $CliStream = [IO.File]::OpenRead($CliSource)
  try {
    $CliSha = [Security.Cryptography.SHA256]::Create()
    $CliHash = ([BitConverter]::ToString($CliSha.ComputeHash($CliStream))).Replace("-", "").ToLowerInvariant()
  } finally {
    $CliStream.Dispose()
    if ($CliSha) { $CliSha.Dispose() }
  }
}
$Entry = [ordered]@{
  version   = $Version
  notes     = $Notes
  pub_date  = $PubDate
  url       = $Url
  signature = $Signature
  file      = $FileName
  sha256    = $Hash
  size      = $Installer.Length
}

$Latest = [ordered]@{
  version   = $Version
  notes     = $Notes
  pub_date  = $PubDate
  platforms = [ordered]@{
    "windows-x86_64" = [ordered]@{
      signature = $Signature
      url       = $Url
    }
  }
}

Copy-Item $Installer.FullName (Join-Path $Feed $FileName) -Force
Copy-Item $SignaturePath (Join-Path $Feed "$FileName.sig") -Force
$ChecksumLines = "$($Hash.ToUpperInvariant())  $FileName`r`n"
if ($CliHash) {
  Copy-Item $CliSource (Join-Path $Feed "apilite-cli.exe") -Force
  $ChecksumLines += "$($CliHash.ToUpperInvariant())  apilite-cli.exe`r`n"
}

$VersionsPath = Join-Path $Feed "versions.json"
$Versions = @()
if (Test-Path $VersionsPath) {
  try {
    $existing = [IO.File]::ReadAllText($VersionsPath, [Text.Encoding]::UTF8) | ConvertFrom-Json
    if ($existing) { $Versions = @($existing) }
  } catch {
    $Versions = @()
  }
}
$Versions = @($Versions | Where-Object { $_.version -ne $Version }) + @([pscustomobject]$Entry)
$Versions = @($Versions | Sort-Object { [version]$_.version } -Descending)

[IO.File]::WriteAllText((Join-Path $Feed "latest.json"), ($Latest | ConvertTo-Json -Depth 10), $Utf8)
[IO.File]::WriteAllText($VersionsPath, ($Versions | ConvertTo-Json -Depth 10), $Utf8)
[IO.File]::WriteAllText((Join-Path $Feed "SHA256SUMS"), $ChecksumLines, $Utf8)
Copy-Item $Installer.FullName (Join-Path $Archive $FileName) -Force

Write-Host ""
Write-Host "Release ready" -ForegroundColor Green
Write-Host "  version:  $Version"
Write-Host "  installer:$($Installer.FullName)"
Write-Host "  size:     $([math]::Round($Installer.Length / 1MB, 2)) MB"
Write-Host "  sha256:   $Hash"
if ($CliHash) {
  Write-Host "  cli:      $CliSource"
  Write-Host "  cli sha:  $CliHash"
}
Write-Host "  feed:     $Feed"
Write-Host "  url:      $Url"
Write-Host ""
Write-Host "GitHub Release:" -ForegroundColor Cyan
Write-Host "  tag:      $Tag"
Write-Host "  upload:   $FileName"
Write-Host "            $FileName.sig"
if ($CliHash) { Write-Host "            apilite-cli.exe" }
Write-Host "            latest.json"
Write-Host "            SHA256SUMS"
Write-Host "  endpoint: $ExpectedEndpoint"
Write-Host "  local:    npm run update:server (set APILITE_UPDATE_BASE_URL=http://127.0.0.1:5900 when testing)" -ForegroundColor DarkGray
