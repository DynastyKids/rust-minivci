$dst = Join-Path $env:ProgramFiles "MiniVCI-RS"
& "$dst\mvci-config.exe" unregister
Remove-Item -Recurse -Force $dst
Write-Host "Removed. Config kept in $env:ProgramData\MiniVCI-RS"
