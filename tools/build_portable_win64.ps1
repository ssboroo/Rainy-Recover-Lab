# Build a fully portable Windows x64 folder: no installer, no machine-wide runtime.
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

$hash = (Get-FileHash target/release/rainy-recover.exe).Hash
if (Test-Path $Output) { Remove-Item $Output -Recurse -Force }
New-Item -ItemType Directory -Path $Output | Out-Null

dotnet publish desktop/RainyRecoverLab.csproj `
    "-p:EngineSha256=$hash" `
    -c Release `
    -r win-x64 `
    --self-contained true `
    -p:PublishSingleFile=false `
    -p:IncludeNativeLibrariesForSelfExtract=false `
    -o $Output
if ($LASTEXITCODE -ne 0) { throw 'Desktop publish failed' }

Copy-Item target/release/rainy-recover.exe $Output
Copy-Item desktop/START-MN.txt $Output
Copy-Item LICENSE $Output
Copy-Item THIRD-PARTY-NOTICES.txt $Output
Copy-Item README-PORTABLE.txt $Output

$gui = Join-Path $Output 'RainyRecoverLab.exe'
$engine = Join-Path $Output 'rainy-recover.exe'
if (!(Test-Path $gui) -or !(Test-Path $engine)) { throw 'Portable package is missing an executable' }
if (!(Test-Path (Join-Path $Output 'coreclr.dll')) -and !(Test-Path (Join-Path $Output 'hostfxr.dll'))) {
    throw 'Self-contained runtime files are missing from the portable folder'
}

python tools/binary_acceptance.py $engine > (Join-Path $Output 'ACCEPTANCE.json')
if ($LASTEXITCODE -ne 0) { throw 'Binary acceptance failed' }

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
Compress-Archive -Path (Join-Path $Output '*') -DestinationPath $zip -Force
$zipHash = (Get-FileHash $zip).Hash
@(
    "$zipHash  $zip"
    Get-Content (Join-Path $Output 'SHA256SUMS.txt')
) | Set-Content SHA256SUMS.txt -Encoding ascii

Write-Host "Portable package ready: $Output"
Write-Host "Archive ready: $zip"
