# Run from the repository root in PowerShell 7 with Windows SDK SignTool on PATH.
param(
    [Parameter(Mandatory)][ValidatePattern('^[0-9A-Fa-f]{40}$')][string]$Thumbprint,
    [Parameter(Mandatory)][ValidatePattern('^https://')][string]$TimestampUrl
)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
if ($PSVersionTable.PSVersion -lt [version]'7.4') { throw 'PowerShell 7.4+ required' }
if (!(Test-Path "Cert:\CurrentUser\My\$Thumbprint")) { throw 'Signing certificate not found' }
$cert = Get-Item "Cert:\CurrentUser\My\$Thumbprint"
if (!$cert.HasPrivateKey -or $cert.NotAfter -lt (Get-Date)) { throw 'Code signing identity unavailable' }
function Set-ReleaseSignature([string]$File) {
    signtool.exe sign /sha1 $Thumbprint /fd SHA256 /tr $TimestampUrl /td SHA256 $File
    signtool.exe verify /pa /all /v $File
    $signature = Get-AuthenticodeSignature $File
    if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Thumbprint -ne $Thumbprint -or !$signature.TimeStamperCertificate) {
        throw "Signature validation failed for $File"
    }
}
cargo test
cargo build --release
$dir = (New-Item -ItemType Directory -Path ('signed-' + [guid]::NewGuid())).FullName
$engine = Join-Path $dir 'rainy-recover.exe'
Copy-Item target/release/rainy-recover.exe $engine
Set-ReleaseSignature $engine
New-Item -ItemType Directory -Path 'desktop/EmbeddedEngine' -Force | Out-Null
Copy-Item $engine 'desktop/EmbeddedEngine/rainy-recover.exe' -Force
$hash = (Get-FileHash $engine).Hash
dotnet publish desktop/RainyRecoverLab.csproj "-p:EngineSha256=$hash" -c Release -r win-x64 --self-contained true -p:PublishSingleFile=true -p:IncludeNativeLibrariesForSelfExtract=true -p:EnableCompressionInSingleFile=true -p:DebugType=None -p:DebugSymbols=false -o $dir
$gui = Join-Path $dir 'RainyRecoverLab-Portable.exe'
Set-ReleaseSignature $gui
Copy-Item LICENSE,THIRD-PARTY-NOTICES.txt $dir
python tools/binary_acceptance.py $engine > "$dir/ACCEPTANCE.json"
$alone = Join-Path $env:TEMP ('rainy-signed-smoke-' + [guid]::NewGuid())
New-Item -ItemType Directory -Path $alone | Out-Null
Copy-Item $gui (Join-Path $alone 'RainyRecoverLab-Portable.exe')
$proc = Start-Process -FilePath (Join-Path $alone 'RainyRecoverLab-Portable.exe') -ArgumentList '--smoke' -WorkingDirectory $alone -PassThru
if (!$proc.WaitForExit(120000)) { $proc.Kill(); throw 'Smoke timeout' }
if ($proc.ExitCode -ne 0) { throw 'Signed package smoke failed' }
$files = Get-ChildItem $dir -File -Recurse | Where-Object Name -ne 'SHA256SUMS.txt'
$files | ForEach-Object {
    $relative = $_.FullName.Substring((Resolve-Path $dir).Path.Length).TrimStart('\','/')
    (Get-FileHash $_.FullName).Hash + '  ' + $relative
} | Set-Content "$dir/SHA256SUMS.txt" -Encoding ascii
Compress-Archive -Path (Join-Path $dir '*') -DestinationPath "$dir.zip"
$check = Join-Path $dir 'archive-check'
Expand-Archive -LiteralPath "$dir.zip" -DestinationPath $check
foreach ($file in $files) {
    $relative = $file.FullName.Substring((Resolve-Path $dir).Path.Length).TrimStart('\','/')
    $unpacked = Join-Path $check $relative
    if ((Get-FileHash $unpacked).Hash -ne (Get-FileHash $file.FullName).Hash) { throw 'Archive content mismatch' }
    if ($unpacked.EndsWith('.exe') -and ((Split-Path $unpacked -Leaf) -in @('RainyRecoverLab-Portable.exe','rainy-recover.exe'))) {
        signtool.exe verify /pa /all /v $unpacked
        if ((Get-AuthenticodeSignature $unpacked).SignerCertificate.Thumbprint -ne $Thumbprint) { throw 'Unexpected publisher' }
    }
}
Get-FileHash "$dir.zip"
