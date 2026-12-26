# Run the offline checks, build the portable application and test its embedded engine.
#Requires -Version 7.4
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
if (-not $IsWindows -or -not [Environment]::Is64BitProcess) { throw 'Windows x64 PowerShell is required.' }
Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    foreach ($command in @('python', 'dotnet', 'cargo')) {
        Get-Command $command -ErrorAction Stop | Out-Null
    }
    python -m unittest discover -s tools -p "test_*.py" -v
    & ./tools/build_portable_win64.ps1 -Output portable
    $exe = (Resolve-Path './RainyRecoverLab-Portable.exe').Path
    $hash = (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash
    $sums = Get-Content -LiteralPath ./SHA256SUMS.txt
    if ($sums -inotcontains "$hash  RainyRecoverLab-Portable.exe") { throw 'Portable checksum mismatch.' }
    $test = Start-Process -FilePath $exe -ArgumentList '--smoke' -PassThru
    if (-not $test.WaitForExit(120000)) {
        $test.Kill($true)
        throw 'Desktop test did not finish within 120 seconds.'
    }
    if ($test.ExitCode -ne 0) { throw "Desktop test failed with exit code $($test.ExitCode)." }
    Write-Host "Synthetic desktop checks passed. Portable build at $exe"
} finally {
    Pop-Location
}
