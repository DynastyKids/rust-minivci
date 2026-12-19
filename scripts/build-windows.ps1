# Native Windows (MSVC) build of all three architectures.
#   rustup target add i686-pc-windows-msvc x86_64-pc-windows-msvc aarch64-pc-windows-msvc
$ErrorActionPreference = "Stop"
Set-Location (Join-Path $PSScriptRoot "..")
$map = @{ "i686-pc-windows-msvc" = "x86"; "x86_64-pc-windows-msvc" = "x64"; "aarch64-pc-windows-msvc" = "arm64" }
foreach ($t in $map.Keys) {
    cargo build --release --target $t -p mvci-j2534 -p mvci-server -p mvci-config
    if ($LASTEXITCODE) { throw "build $t failed" }
    $a = $map[$t]; $d = "dist\MiniVCI-RS-windows-$a"; $o = "target\$t\release"
    New-Item -ItemType Directory -Force $d | Out-Null
    Copy-Item "$o\mvci_j2534.dll" "$d\mvci_j2534_$a.dll"
    Copy-Item "$o\mvci-server.exe", "$o\mvci-config.exe", "packaging\windows\*", "README.md", "README.zh.md", "docs\*.md" $d
}
foreach ($a in "x64", "arm64") { Copy-Item "dist\MiniVCI-RS-windows-x86\mvci_j2534_x86.dll" "dist\MiniVCI-RS-windows-$a\" }
Get-ChildItem dist -Directory | ForEach-Object {
    Compress-Archive -Force -Path $_.FullName -DestinationPath "dist\$($_.Name).zip"
}
Write-Host "done: dist\"
