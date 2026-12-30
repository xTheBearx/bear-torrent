# Run with pwsh on any desktop. No installation or registry access.
$ErrorActionPreference = 'Stop'
$work = Join-Path ([IO.Path]::GetTempPath()) "Bear Torrent $([guid]::NewGuid())"
$unpack = Join-Path $PSScriptRoot 'unpack-windows.ps1'

function Test-Source($Folder, $Expected, [hashtable]$Arguments = @{}) {
    # Stop the installer at the copy step, before it sets any associations.
    function Copy-Item(
        [string]$LiteralPath,
        [string]$Destination,
        [switch]$Force
    ) {
        if ((Get-Content -LiteralPath $LiteralPath -Raw) -ne $Expected) {
            throw "Wrong executable: $LiteralPath"
        }
        throw 'Test copy complete'
    }
    try {
        & (Join-Path $Folder 'integration/install.ps1') @Arguments
        throw 'Installer did not copy the executable'
    } catch {
        if ($_.Exception.Message -ne 'Test copy complete') { throw }
    }
}

function Test-LockedUninstaller {
    $folder = Join-Path $env:LOCALAPPDATA 'Programs/Bear Torrent'
    $binary = Join-Path $folder 'uninstall.exe'
    New-Item -ItemType Directory -Path $folder -Force | Out-Null
    Set-Content -LiteralPath $binary -Value 'test'
    $attempts = [ref]0
    function Start-Process {
        $process = [pscustomobject]@{ ExitCode = 0 }
        $process | Add-Member -MemberType ScriptMethod -Name Dispose -Value {
            return
        }
        $process
    }
    function Remove-Item([string]$LiteralPath, [switch]$Force) {
        if ($LiteralPath -eq $binary) {
            $attempts.Value++
            if ($attempts.Value -eq 1) {
                throw [System.UnauthorizedAccessException]::new('Image in use')
            }
        }
        $options = @{ LiteralPath = $LiteralPath; Force = $Force }
        Microsoft.PowerShell.Management\Remove-Item @options
    }
    & (Join-Path $PSScriptRoot 'uninstall.ps1')
    if ($attempts.Value -ne 2 -or (Test-Path -LiteralPath $folder)) {
        throw 'Uninstaller cleanup did not retry a locked executable'
    }
}

$oldLocal = $env:LOCALAPPDATA
try {
    $env:LOCALAPPDATA = Join-Path $work 'local'
    Test-LockedUninstaller
    $files = Join-Path $work 'files'
    $root = Join-Path $work 'bear-torrent-test'
    $scripts = Join-Path $root 'integration'
    New-Item -ItemType Directory -Path $files, $scripts -Force | Out-Null
    $installer = Join-Path $PSScriptRoot 'install.ps1'
    Copy-Item -LiteralPath $installer -Destination $scripts
    $exe = Join-Path $root 'bear-torrent.exe'
    $zip = Join-Path $files 'portable.zip'
    $override = Join-Path $files 'test-setup.exe'
    Set-Content -LiteralPath $exe -Value 'portable' -NoNewline
    Set-Content -LiteralPath $override -Value 'override' -NoNewline
    Compress-Archive -LiteralPath $root -DestinationPath $zip
    $program = & $unpack $files (Join-Path $work 'zip')
    Test-Source (Split-Path $program) 'portable'
    Test-Source (Split-Path $program) 'override' @{ Binary = $override }

    $release = Join-Path $root 'target/release'
    New-Item -ItemType Directory -Path $release -Force | Out-Null
    Move-Item -LiteralPath $exe -Destination $release
    $source = Join-Path $release 'bear-torrent.exe'
    Set-Content -LiteralPath $source -Value 'source' -NoNewline
    Test-Source $root 'source'

    # An ambiguous archive must fail before any program is launched.
    Copy-Item -LiteralPath $program -Destination $root
    Compress-Archive -LiteralPath $root -DestinationPath $zip -Force
    try {
        & $unpack $files (Join-Path $work 'ambiguous')
        throw 'Ambiguous archive accepted'
    } catch {
        $expected = 'Expected a single bear-torrent.exe in the ZIP'
        if ($_.Exception.Message -ne $expected) { throw }
    }
} finally {
    $env:LOCALAPPDATA = $oldLocal
    Remove-Item -LiteralPath $work -Recurse -Force
}
