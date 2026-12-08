param(
    [string]$Archive,
    [string]$Destination = (Join-Path $PSScriptRoot '../../../target/mapgyver-omt-runtime')
)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$omtVersion = '1.0.0.19'
$omtAsset = "OpenMediaTransport.Binaries.Release.v$omtVersion.zip"
$omtSha256 = 'c62460174499dabe703e3e57372daf5f1dd95f890355d11e30052b9ed35bdac4'
$omtDefaultArchive = !$Archive
if ($omtDefaultArchive) {
    $omtCache = Join-Path $env:LOCALAPPDATA "MapGyver/tool-cache/omt/$omtVersion"
    New-Item -ItemType Directory -Force -Path $omtCache | Out-Null
    $Archive = Join-Path $omtCache $omtAsset
}
function Test-OmtArchive([string]$Path) {
    (Test-Path -LiteralPath $Path -PathType Leaf) -and
    ((Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash -eq $omtSha256)
}
if (!(Test-OmtArchive $Archive)) {
    if (!$omtDefaultArchive) { throw "OMT archive does not match the pinned SHA-256: $Archive" }
    $omtDownload = "$Archive.$([Guid]::NewGuid().ToString('N')).download"
    try {
        $omtUrl = "https://github.com/openmediatransport/libomtnet/releases/download/v$omtVersion/$omtAsset"
        Invoke-WebRequest -UseBasicParsing -Uri $omtUrl -OutFile $omtDownload
        if (!(Test-OmtArchive $omtDownload)) { throw 'Downloaded OMT SDK has an unexpected SHA-256' }
        Move-Item -LiteralPath $omtDownload -Destination $Archive -Force
    } finally {
        if (Test-Path -LiteralPath $omtDownload) { Remove-Item -LiteralPath $omtDownload -Force }
    }
}

$omtStage = New-Item -ItemType Directory -Force -Path $Destination
# Flatten only the files needed by libomt. The archive was verified before extraction.
& tar.exe -xf $Archive -C $omtStage.FullName --strip-components 2 Libraries/Winx64/libomt.dll Libraries/Winx64/libvmx.dll
if ($LASTEXITCODE -ne 0) { throw 'Could not extract the OMT runtime' }
& tar.exe -xf $Archive -C $omtStage.FullName LICENSE.txt
if ($LASTEXITCODE -ne 0) { throw 'Could not extract the OMT runtime license' }
