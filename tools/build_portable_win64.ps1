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

$sample = Join-Path $Output 'Rainy-Sample.img'
$fixtureDir = [IO.Directory]::CreateTempSubdirectory('rainy-ntfs-')
try {
    $ntfs = Join-Path $fixtureDir.FullName 'ntfs.img'
    dotnet run --project tools/DeletedSample/DeletedSample.csproj -c Release -- (Resolve-Path 'desktop/Assets/RainDisk.ico').Path ([IO.Path]::GetFullPath($sample)) $ntfs
    if ($LASTEXITCODE -ne 0) { throw 'Could not generate the deleted-file samples' }
    python tools/check_deleted_sample.py $engineSrc $sample $ntfs
    if ($LASTEXITCODE -ne 0) { throw 'Deleted file verification failed' }
} finally {
    Remove-Item -LiteralPath $fixtureDir.FullName -Recurse -Force
}
$sampleHash = (Get-FileHash -LiteralPath $sample).Hash
$env:RAINY_DELETED_SAMPLE = (Resolve-Path -LiteralPath $sample).Path
try {
    cargo test --bin rainy-recover windows_publication_preserves_name_collisions -- --nocapture
    if ($LASTEXITCODE -ne 0) { throw 'Windows publication failed' }
} finally {
    Remove-Item Env:RAINY_DELETED_SAMPLE -ErrorAction SilentlyContinue
}
$previewLog = Join-Path $env:TEMP ('rainy-check-' + [guid]::NewGuid() + '.log')
try {
    $p = Start-Process -FilePath (Resolve-Path -LiteralPath $gui).Path -ArgumentList '--smoke' -WorkingDirectory (Resolve-Path $Output).Path -RedirectStandardError $previewLog -PassThru
    if (!$p.WaitForExit(120000)) { $p.Kill($true); throw 'Sample preview timed out' }
    $report = Get-Content -LiteralPath $previewLog -Raw
    Write-Host $report
    if ($p.ExitCode -ne 0 -or !$report -or $report -notmatch 'Rainy sample - WPF selected') { throw 'No verified deleted-file preview' }
} finally {
    Remove-Item -LiteralPath $previewLog -Force -ErrorAction SilentlyContinue
}
if ((Get-FileHash -LiteralPath $sample).Hash -ne $sampleHash) { throw 'Sample was modified by recovery' }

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
$files = @('RainyRecoverLab-Portable.exe', 'LICENSE', 'THIRD-PARTY-NOTICES.txt', 'START-MN.txt', 'Rainy-Sample.img')
$zipStage = Join-Path $env:TEMP ('rainy-zip-' + [guid]::NewGuid())
New-Item -ItemType Directory -Path $zipStage | Out-Null
try {
    # The internal manifest describes just the payload. Only the external
    # manifest can contain the checksum of the finished archive.
    $entries = foreach ($name in $files) {
        $original = Join-Path $Output $name
        Copy-Item -LiteralPath $original -Destination $zipStage
        (Get-FileHash -LiteralPath $original -Algorithm SHA256).Hash + '  ' + $name
    }
    $entries | Set-Content (Join-Path $zipStage 'SHA256SUMS.txt') -Encoding ascii
    Compress-Archive -Path (Join-Path $zipStage '*') -DestinationPath $zip -Force
    $check = Join-Path $zipStage 'check'
    Expand-Archive -LiteralPath $zip -DestinationPath $check
    foreach ($name in ($files + 'SHA256SUMS.txt')) {
        $inZip = (Get-FileHash -LiteralPath (Join-Path $check $name)).Hash
        $expected = (Get-FileHash -LiteralPath (Join-Path $zipStage $name)).Hash
        if ($expected -ne $inZip) { throw "Archive content mismatch for $name" }
    }
} finally {
    Remove-Item -LiteralPath $zipStage -Recurse -Force
}
$exeHash = (Get-FileHash $published).Hash
$zipHash = (Get-FileHash $zip).Hash
@(
    "$exeHash  RainyRecoverLab-Portable.exe"
    "$zipHash  $zip"
) | Set-Content SHA256SUMS.txt -Encoding ascii

Write-Host "Portable executable ready: $published"
Write-Host "Archive ready: $zip"
