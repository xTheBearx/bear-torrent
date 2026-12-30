# Install Bear Torrent and register Windows handlers for the current user.
param([string]$Binary)
$ErrorActionPreference = 'Stop'
if (-not $PSBoundParameters.ContainsKey('Binary')) {
    # In the ZIP the executable is beside the integration folder.
    $Binary = Join-Path $PSScriptRoot '..\bear-torrent.exe'
    if (-not (Test-Path -LiteralPath $Binary -PathType Leaf)) {
        $Binary = Join-Path $PSScriptRoot '..\target\release\bear-torrent.exe'
    }
}
if (-not (Test-Path -LiteralPath $Binary -PathType Leaf)) {
    throw "Cannot find the Bear Torrent program at $Binary"
}
$dir = Join-Path $env:LOCALAPPDATA 'Programs\Bear Torrent'
$exe = Join-Path $dir 'bear-torrent.exe'
New-Item -ItemType Directory -Force -Path $dir | Out-Null
Copy-Item -LiteralPath $Binary -Destination $exe -Force
$command = '"{0}" "%1"' -f $exe

function Set-BearValue([string]$Path, [string]$Name, [string]$Value) {
    $key = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey($Path)
    try { $key.SetValue($Name, $Value) } finally { $key.Dispose() }
}

$classes = 'Software\Classes'
$cap = 'Software\BearTorrent\Capabilities'
foreach ($kind in @('Magnet','Torrent')) {
    $prog = "$classes\BearTorrent.$kind"
    Set-BearValue $prog '' "Bear Torrent ($kind)"
    Set-BearValue "$prog\DefaultIcon" '' ('"{0}",0' -f $exe)
    Set-BearValue "$prog\shell\open\command" '' $command
}
Set-BearValue "$classes\BearTorrent.Magnet" 'URL Protocol' ''
if (-not (Test-Path "HKCU:\$classes\magnet") -and
    -not (Test-Path "HKLM:\$classes\magnet")) {
    Set-BearValue "$classes\magnet" '' 'URL:Magnet'
    Set-BearValue "$classes\magnet" 'URL Protocol' ''
    Set-BearValue "$classes\magnet\shell\open\command" '' $command
}
# The same for .torrent files. An entry left by a removed app does not count.
Set-BearValue "$classes\.torrent\OpenWithProgids" 'BearTorrent.Torrent' ''
$root = [Microsoft.Win32.Registry]::ClassesRoot
function Get-ClassDefault([string]$Path) {
    $key = $root.OpenSubKey($Path)
    if ($key) { try { [string]$key.GetValue('') } finally { $key.Dispose() } }
}
$owner = Get-ClassDefault '.torrent'
if (-not $owner -or -not (Get-ClassDefault "$owner\shell\open\command")) {
    Set-BearValue "$classes\.torrent" '' 'BearTorrent.Torrent'
}
Set-BearValue $cap 'ApplicationName' 'Bear Torrent'
$description = 'Open magnet links and BitTorrent files'
Set-BearValue $cap 'ApplicationDescription' $description
Set-BearValue "$cap\URLAssociations" 'magnet' 'BearTorrent.Magnet'
Set-BearValue "$cap\FileAssociations" '.torrent' 'BearTorrent.Torrent'
# Windows shows notifications only from apps it knows.
Set-BearValue "$classes\AppUserModelId\BearTorrent" 'DisplayName' 'Bear Torrent'
Set-BearValue 'Software\RegisteredApplications' 'Bear Torrent' $cap
Write-Host ("Installed $exe. " +
    'Choose Bear Torrent for MAGNET and .torrent in Default apps.')
Start-Process 'ms-settings:defaultapps'
