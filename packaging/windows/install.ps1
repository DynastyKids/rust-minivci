# MiniVCI-RS Windows installer (run as Administrator).
# Copies the files to "C:\Program Files\MiniVCI-RS" and registers the J2534
# driver for 32-bit apps (Techstream, most OEM tools) and 64-bit apps.
$ErrorActionPreference = "Stop"
$src = Split-Path -Parent $MyInvocation.MyCommand.Path
$dst = Join-Path $env:ProgramFiles "MiniVCI-RS"
if (-not ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    Start-Process powershell -Verb RunAs -ArgumentList "-ExecutionPolicy Bypass -File `"$($MyInvocation.MyCommand.Path)`""
    exit
}
New-Item -ItemType Directory -Force -Path $dst | Out-Null
Copy-Item "$src\*.dll", "$src\*.exe" -Destination $dst -Force
& "$dst\mvci-config.exe" register
$cfgDir = Join-Path $env:ProgramData "MiniVCI-RS"
New-Item -ItemType Directory -Force -Path $cfgDir | Out-Null
# Let non-admin processes (the diagnostic app) read the config.
icacls $cfgDir /grant "*S-1-5-32-545:(OI)(CI)RX" | Out-Null
Write-Host "Installed to $dst. Start 'mvci-config.exe' to choose USB / remote mode."
Start-Process "$dst\mvci-config.exe"
