# Removes what install.ps1 added. Downloads and settings are kept.
$ErrorActionPreference = 'Stop'
$dir = Join-Path $env:LOCALAPPDATA 'Programs\Bear Torrent'
$exe = Join-Path $dir 'bear-torrent.exe'

# The setup program brings its own uninstaller.
$setup = Join-Path $dir 'uninstall.exe'
if (Test-Path -LiteralPath $setup) {
    # It expects this folder last and without quotes, and only then waits until it is done.
    $run = Start-Process -FilePath $setup -ArgumentList "/S _?=$dir" -Wait -PassThru
    if ($run.ExitCode) { throw 'Could not remove Bear Torrent. Close it and try again.' }
    Remove-Item -LiteralPath $setup -Force
    if (-not (Get-ChildItem -LiteralPath $dir -Force)) { Remove-Item -LiteralPath $dir }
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
foreach ($path in @('Software\Classes\BearTorrent.Magnet', 'Software\Classes\BearTorrent.Torrent', 'Software\BearTorrent')) {
    $user.DeleteSubKeyTree($path, $false)
}
$apps = $user.OpenSubKey('Software\RegisteredApplications', $true)
if ($apps) {
    try { $apps.DeleteValue('Bear Torrent', $false) } finally { $apps.Dispose() }
}
Write-Host 'Bear Torrent removed. Downloads and settings were kept.'
