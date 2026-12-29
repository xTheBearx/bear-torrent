# Removes what install.ps1 added. Downloads and settings are kept.
$ErrorActionPreference = 'Stop'
$dir = Join-Path $env:LOCALAPPDATA 'Programs\Bear Torrent'
$exe = Join-Path $dir 'bear-torrent.exe'

# The setup program brings its own uninstaller.
$setup = Join-Path $dir 'uninstall.exe'
if (Test-Path -LiteralPath $setup) {
    # Run in place for a reliable exit code. Even after the process has
    # exited, Windows on ARM can briefly keep the image file locked.
    $run = Start-Process -FilePath $setup -ArgumentList "/S _?=$dir" -Wait -PassThru
    try {
        if ($run.ExitCode -or (Test-Path -LiteralPath $exe)) {
            throw 'Could not remove Bear Torrent. Close it and try again.'
        }
    } finally {
        $run.Dispose()
    }
    $limit = [Diagnostics.Stopwatch]::StartNew()
    while (Test-Path -LiteralPath $setup) {
        try {
            Remove-Item -LiteralPath $setup -Force -ErrorAction Stop
        } catch [System.UnauthorizedAccessException], [System.IO.IOException] {
            if ($limit.Elapsed.TotalSeconds -ge 30) { throw }
            Start-Sleep -Milliseconds 250
        }
    }
    if ((Test-Path -LiteralPath $dir) -and -not (Get-ChildItem -LiteralPath $dir -Force)) {
        Remove-Item -LiteralPath $dir
    }
    Write-Host 'Bear Torrent removed. Downloads and settings were kept.'
    return
}

# Delete the program first. This fails if it is still running, before any other change.
if (Test-Path -LiteralPath $exe) {
    try { Remove-Item -LiteralPath $exe -Force }
    catch { throw "Could not remove $exe. Close Bear Torrent and try again. $_" }
}
if ((Test-Path -LiteralPath $dir) -and -not (Get-ChildItem -LiteralPath $dir -Force)) {
    Remove-Item -LiteralPath $dir
}

# Remove the shared magnet key only if it still points at this program.
$user = [Microsoft.Win32.Registry]::CurrentUser
$magnet = 'Software\Classes\magnet'
$key = $user.OpenSubKey("$magnet\shell\open\command")
if ($key) {
    try { $current = [string]$key.GetValue('') } finally { $key.Dispose() }
    if ($current.StartsWith(('"{0}"' -f $exe), [StringComparison]::OrdinalIgnoreCase)) {
        $user.DeleteSubKeyTree($magnet, $false)
    }
}
$type = 'Software\Classes\.torrent'
$key = $user.OpenSubKey($type, $true)
if ($key) {
    try { if ($key.GetValue('') -eq 'BearTorrent.Torrent') { $key.DeleteValue('', $false) } } finally { $key.Dispose() }
}
$key = $user.OpenSubKey("$type\OpenWithProgids", $true)
if ($key) {
    try { $key.DeleteValue('BearTorrent.Torrent', $false) } finally { $key.Dispose() }
}
# Keep these keys if another app uses them.
foreach ($path in @("$type\OpenWithProgids", $type)) {
    $key = $user.OpenSubKey($path)
    if ($key) {
        try { $empty = -not $key.SubKeyCount -and -not $key.ValueCount } finally { $key.Dispose() }
        if ($empty) { $user.DeleteSubKey($path, $false) }
    }
}
foreach ($path in @('Software\Classes\BearTorrent.Magnet', 'Software\Classes\BearTorrent.Torrent', 'Software\Classes\AppUserModelId\BearTorrent', 'Software\BearTorrent')) {
    $user.DeleteSubKeyTree($path, $false)
}
$apps = $user.OpenSubKey('Software\RegisteredApplications', $true)
if ($apps) {
    try { $apps.DeleteValue('Bear Torrent', $false) } finally { $apps.Dispose() }
}
Write-Host 'Bear Torrent removed. Downloads and settings were kept.'
