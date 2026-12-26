# Build a single-file portable Windows x64 executable.
# Run from the repository root in PowerShell 7.
param(
    [string]$Output = 'portable'
)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
if ($PSVersionTable.PSVersion -lt [version]'7.4') { throw 'PowerShell 7.4+ required' }
if (!(Test-Path 'desktop/RainyRecoverLab.csproj')) { throw 'Run this script from the repository root' }

cargo test --verbose
if ($LASTEXITCODE -ne 0) { throw 'cargo test failed' }
cargo build --release
if ($LASTEXITCODE -ne 0) { throw 'Engine build failed' }

$engineSrc = 'target/release/rainy-recover.exe'
if (!(Test-Path $engineSrc)) { throw 'rainy-recover.exe was not built' }
New-Item -ItemType Directory -Path 'desktop/EmbeddedEngine' -Force | Out-Null
Copy-Item $engineSrc 'desktop/EmbeddedEngine/rainy-recover.exe' -Force
$hash = (Get-FileHash 'desktop/EmbeddedEngine/rainy-recover.exe').Hash

if (Test-Path $Output) { Remove-Item $Output -Recurse -Force }
New-Item -ItemType Directory -Path $Output | Out-Null

dotnet publish desktop/RainyRecoverLab.csproj `
    "-p:EngineSha256=$hash" `
    -c Release `
    -r win-x64 `
    --self-contained true `
    -p:PublishSingleFile=true `
    -p:IncludeNativeLibrariesForSelfExtract=true `
    -p:EnableCompressionInSingleFile=true `
    -p:DebugType=None `
    -p:DebugSymbols=false `
    -o $Output
if ($LASTEXITCODE -ne 0) { throw 'Desktop publish failed' }

$gui = Join-Path $Output 'RainyRecoverLab-Portable.exe'
if (!(Test-Path $gui)) { throw 'RainyRecoverLab-Portable.exe is missing' }
$dlls = @(Get-ChildItem $Output -Filter '*.dll' -File -ErrorAction SilentlyContinue)
if ($dlls.Count -gt 0) { throw "Single-file publish left DLL files: $($dlls.Name -join ', ')" }
if (Test-Path (Join-Path $Output 'rainy-recover.exe')) { throw 'rainy-recover.exe must stay embedded, not sit beside the GUI' }

Copy-Item LICENSE $Output
Copy-Item THIRD-PARTY-NOTICES.txt $Output
Copy-Item README-PORTABLE.txt $Output
Copy-Item desktop/START-MN.txt $Output

python tools/binary_acceptance.py $engineSrc > (Join-Path $Output 'ACCEPTANCE.json')
if ($LASTEXITCODE -ne 0) { throw 'Binary acceptance failed' }

$published = Join-Path (Get-Location) 'RainyRecoverLab-Portable.exe'
Copy-Item $gui $published -Force

Get-ChildItem $Output -File -Recurse |
    Where-Object Name -ne 'SHA256SUMS.txt' |
    Sort-Object FullName |
    ForEach-Object {
        $relative = $_.FullName.Substring((Resolve-Path $Output).Path.Length).TrimStart('\', '/')
        (Get-FileHash $_.FullName).Hash + '  ' + $relative
    } |
    Set-Content (Join-Path $Output 'SHA256SUMS.txt') -Encoding ascii

$zip = 'RainyRecoverLab-win-x64-portable.zip'
if (Test-Path $zip) { Remove-Item $zip -Force }
$zipStage = Join-Path $env:TEMP ('rainy-zip-' + [guid]::NewGuid())
New-Item -ItemType Directory -Path $zipStage | Out-Null
Copy-Item $gui (Join-Path $zipStage 'RainyRecoverLab-Portable.exe')
Copy-Item LICENSE (Join-Path $zipStage 'LICENSE')
Compress-Archive -Path (Join-Path $zipStage '*') -DestinationPath $zip -Force
Remove-Item $zipStage -Recurse -Force
$zipHash = (Get-FileHash $zip).Hash
$exeHash = (Get-FileHash $published).Hash
@(
    "$exeHash  RainyRecoverLab-Portable.exe"
    "$zipHash  $zip"
    Get-Content (Join-Path $Output 'SHA256SUMS.txt')
) | Set-Content SHA256SUMS.txt -Encoding ascii
Copy-Item SHA256SUMS.txt (Join-Path $zipStage 'SHA256SUMS.txt') -ErrorAction SilentlyContinue
# Refresh zip so it contains the single exe, LICENSE, and SHA256SUMS.txt
if (Test-Path $zip) { Remove-Item $zip -Force }
$zipStage = Join-Path $env:TEMP ('rainy-zip-' + [guid]::NewGuid())
New-Item -ItemType Directory -Path $zipStage | Out-Null
Copy-Item $gui (Join-Path $zipStage 'RainyRecoverLab-Portable.exe')
Copy-Item LICENSE (Join-Path $zipStage 'LICENSE')
Copy-Item SHA256SUMS.txt (Join-Path $zipStage 'SHA256SUMS.txt')
Compress-Archive -Path (Join-Path $zipStage '*') -DestinationPath $zip -Force
Remove-Item $zipStage -Recurse -Force
$zipHash = (Get-FileHash $zip).Hash
@(
    "$exeHash  RainyRecoverLab-Portable.exe"
    "$zipHash  $zip"
) | Set-Content SHA256SUMS.txt -Encoding ascii

Write-Host "Portable executable ready: $published"
Write-Host "Archive ready: $zip"
