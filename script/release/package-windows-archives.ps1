[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [string]$SourceDirectory,

    [Parameter(Mandatory = $true)]
    [string]$DistDirectory,

    [Parameter(Mandatory = $true)]
    [ValidateSet("x64", "arm64")]
    [string]$Arch,

    # With a ck.exe that script/first-install/take-ck.py verified, package
    # Alfonso Setup instead: the program a person downloads first to set
    # CortexKit up, which is the app under another name with ck.exe beside it.
    # Its license texts come from beside it, where take-ck.py wrote them.
    # Without them a tag build stops, and any other build says so and goes on.
    [string]$SetupCk
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$app = Join-Path $SourceDirectory "alfonso-desktop.exe"
# The app starts its PDF reader from the folder it runs from, so the reader
# goes beside Alfonso.exe at the archive's root under its built name.
$pdfReader = Join-Path $SourceDirectory "alfonso-desktop-pdf.exe"
$launcher = Join-Path $SourceDirectory "alfonso-launcher.exe"
$binaries = if ($SetupCk) { @($app, $SetupCk) } else { @($app, $pdfReader, $launcher) }
# The license texts of everything in the archive, which every download carries.
$notices = Join-Path $SourceDirectory "THIRD-PARTY-NOTICES.md"
foreach ($binary in $binaries) {
    if (-not (Test-Path -LiteralPath $binary -PathType Leaf)) {
        throw "Missing release binary: $binary"
    }
}
if (-not (Test-Path -LiteralPath $notices -PathType Leaf) -or (Get-Item -LiteralPath $notices).Length -eq 0) {
    throw "Missing license texts: $notices"
}
# The picture the Start menu's shortcut shows. ck copies it to a place outside
# the app, so that an update leaves an icon the person picked alone.
$picture = Join-Path $PSScriptRoot "../../assets/icon/Alfonso.ico"
$ckNotices = $null
if ($SetupCk) {
    # The folder part is empty for a ck.exe named without one.
    $ckFolder = Split-Path -Parent $SetupCk
    $ckNotices = if ($ckFolder) { Join-Path $ckFolder "ck-THIRD-PARTY-NOTICES.md" } else { "ck-THIRD-PARTY-NOTICES.md" }
    if (-not (Test-Path -LiteralPath $ckNotices -PathType Leaf) -or (Get-Item -LiteralPath $ckNotices).Length -eq 0) {
        if ($env:GITHUB_EVENT_NAME -eq "push") {
            throw "A tag build of Alfonso Setup needs the license texts of its ck: $ckNotices"
        }
        Write-Output "Alfonso Setup is packed without the license texts of its ck: $ckNotices"
        $ckNotices = $null
    }
}

$product = if ($SetupCk) { "alfonso-setup" } else { "alfonso-desktop" }
$archiveName = "$product-windows-$Arch.zip"
$archive = Join-Path $DistDirectory $archiveName
$sidecar = "$archive.sha256"
New-Item -ItemType Directory -Force -Path $DistDirectory | Out-Null
$staging = New-Item -ItemType Directory -Path (Join-Path ([System.IO.Path]::GetTempPath()) ([guid]::NewGuid()))
try {
    if ($SetupCk) {
        # The program's own name tells it that it is the setup program
        # (is_setup_program in crates/wire/src/instance.rs), and it runs the
        # file called ck.exe beside it.
        $appCopy = Join-Path $staging.FullName "Alfonso Setup.exe"
        $ckCopy = Join-Path $staging.FullName "ck.exe"
        Copy-Item -LiteralPath $SetupCk -Destination $ckCopy
        $files = @($appCopy, $ckCopy, $notices)
        if ($ckNotices) { $files += $ckNotices }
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
