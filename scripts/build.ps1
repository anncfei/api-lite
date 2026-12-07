$ErrorActionPreference = "Stop"
Set-Location (Split-Path -Parent $PSScriptRoot)
& (Join-Path $PSScriptRoot "with-msvc.ps1") npx tauri build
exit $LASTEXITCODE
