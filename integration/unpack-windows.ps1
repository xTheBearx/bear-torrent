# Extract the portable archive once. All release checks use this exact file.
param([string]$Artifacts = 'files', [string]$Destination = 'zip')
$ErrorActionPreference = 'Stop'
$archives = @(Get-ChildItem -LiteralPath $Artifacts -Filter '*.zip' -File)
if ($archives.Count -ne 1) { throw 'Expected a single portable ZIP' }
if (Test-Path -LiteralPath $Destination) {
    throw "Extraction folder already exists: $Destination"
}
Expand-Archive -LiteralPath $archives[0].FullName -DestinationPath $Destination
$search = @{ LiteralPath = $Destination; Filter = 'bear-torrent.exe' }
$programs = @(Get-ChildItem @search -Recurse -File)
if ($programs.Count -ne 1) {
    throw 'Expected a single bear-torrent.exe in the ZIP'
}
$programs[0].FullName
