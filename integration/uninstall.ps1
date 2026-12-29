# Removes what install.ps1 added. Downloads and settings are kept.
$ErrorActionPreference = 'Stop'
$dir = Join-Path $env:LOCALAPPDATA 'Programs\Bear Torrent'
$exe = Join-Path $dir 'bear-torrent.exe'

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
