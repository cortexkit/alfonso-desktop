[CmdletBinding(DefaultParameterSetName = "Desktop")]
param(
    [Parameter(Mandatory = $true)]
    [string]$SourceDirectory,

    [Parameter(Mandatory = $true)]
    [string]$DistDirectory,

    [Parameter(Mandatory = $true)]
    [ValidateSet("x64", "arm64")]
    [string]$Arch,

    # Explorer runs a ZIP member without unpacking its neighbors.
    [Parameter(Mandatory = $true, ParameterSetName = "Setup")]
    [ValidateSet("zip", "exe")]
    [string]$Setup
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$app = Join-Path $SourceDirectory "alfonso-desktop.exe"
# The bare download is an alternative to the Setup ZIP, not another asset.
if ($Setup -eq "exe") {
    New-Item -ItemType Directory -Force -Path $DistDirectory | Out-Null
    Copy-Item -LiteralPath $app -Destination (Join-Path $DistDirectory "alfonso-setup-windows-$Arch.exe")
    return
}
# The app starts its PDF reader from the folder it runs from, so the reader
# goes beside Alfonso.exe at the archive's root under its built name.
$pdfReader = Join-Path $SourceDirectory "alfonso-desktop-pdf.exe"
$launcher = Join-Path $SourceDirectory "alfonso-launcher.exe"
$binaries = if ($Setup) { @($app) } else { @($app, $pdfReader, $launcher) }
# Setup has the license texts built in; the update also carries a file.
$notices = Join-Path $SourceDirectory "THIRD-PARTY-NOTICES.md"
foreach ($binary in $binaries) {
    if (-not (Test-Path -LiteralPath $binary -PathType Leaf)) {
        throw "Missing release binary: $binary"
    }
}
if (-not $Setup -and (-not (Test-Path -LiteralPath $notices -PathType Leaf) -or (Get-Item -LiteralPath $notices).Length -eq 0)) {
    throw "Missing license texts: $notices"
}
# The picture the Start menu's shortcut shows. ck copies it to a place outside
# the app, so that an update leaves an icon the person picked alone.
$picture = Join-Path $PSScriptRoot "../../assets/icon/Alfonso.ico"
$product = if ($Setup) { "alfonso-setup" } else { "alfonso-desktop" }
$archiveName = "$product-windows-$Arch.zip"
$archive = Join-Path $DistDirectory $archiveName
$sidecar = "$archive.sha256"
New-Item -ItemType Directory -Force -Path $DistDirectory | Out-Null
$staging = New-Item -ItemType Directory -Path (Join-Path ([System.IO.Path]::GetTempPath()) ([guid]::NewGuid()))
try {
    if ($Setup) {
        # The program's own name tells it that it is the setup program
        # (is_setup_program in crates/wire/src/instance.rs).
        $appCopy = Join-Path $staging.FullName "Alfonso Setup.exe"
        $files = @($appCopy)
    } else {
        # The launcher looks for the app by its product filename beside itself.
        $appCopy = Join-Path $staging.FullName "Alfonso.exe"
        $files = @($appCopy, $pdfReader, $launcher, $notices, $picture)
    }
    Copy-Item -LiteralPath $app -Destination $appCopy
    Remove-Item -LiteralPath $archive, $sidecar -Force -ErrorAction SilentlyContinue
    Compress-Archive -LiteralPath $files -DestinationPath $archive
    $hash = (Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash.ToLowerInvariant()
    # Match shasum byte for byte, including the two spaces and LF on Windows.
    Set-Content -LiteralPath $sidecar -Value "$hash  $archiveName`n" -Encoding ascii -NoNewline
} finally {
    Remove-Item -LiteralPath $staging.FullName -Recurse -Force
}
