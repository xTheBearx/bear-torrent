# Configure GitHub release secrets using the original Bear Torrent PFX.
#Requires -Version 7.0
using namespace System.Security.Cryptography.X509Certificates

[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Pfx,
    [switch]$All
)

$ErrorActionPreference = 'Stop'
$OutputEncoding = [Text.UTF8Encoding]::new($false)
$repositories = @('bear-torrent')
if ($All) { $repositories = 'bear-player', 'bear-pdf', 'bear-torrent' }

function Get-ReleaseSettings($endpoint) {
    $json = gh api --hostname github.com $endpoint
    if ($LASTEXITCODE) { throw "Failed to read $endpoint" }
    return $json | ConvertFrom-Json
}

function Assert-ReleasePolicy($repo) {
    $path = "repos/xTheBearx/$repo/environments/release"
    $settings = Get-ReleaseSettings $path
    $rules = Get-ReleaseSettings "$path/deployment-branch-policies"
    $type, $name = 'tag', 'v*'
    if ($repo -eq 'bear-torrent') { $type, $name = 'branch', 'main' }
    $rule = @($rules.branch_policies)[0]
    if (!$settings.deployment_branch_policy.custom_branch_policies -or
        $rules.total_count -ne 1 -or $rule.type -cne $type -or
        $rule.name -cne $name) {
        throw "Restrict $repo's release environment to $type $name only."
    }
}

function Set-ReleaseSecret($repo, $name, $value) {
    # Pass the secret through standard input, never on the command line.
    $target = "github.com/xTheBearx/$repo"
    $value | gh secret set $name --repo $target --env release
    if ($LASTEXITCODE) { throw "Failed to set $name for $repo. Retry setup." }
}

if ($env:GH_DEBUG) { throw 'Disable GH_DEBUG before configuring secrets.' }
$file = Get-Item -LiteralPath $Pfx
if ($file.Length -gt 36KB) { throw 'Base64 PFX would exceed 48 KiB.' }
$pin = Join-Path $PSScriptRoot 'Bear-Windows.cer'
$expected = (Get-FileHash -LiteralPath $pin -Algorithm SHA256).Hash
$bytes = [IO.File]::ReadAllBytes($file.FullName)
$certs = [X509Certificate2Collection]::new()
$password = Read-Host 'PFX password' -AsSecureString
try {
    if (!$password.Length) { throw 'A PFX password is required.' }
    $plain = [Net.NetworkCredential]::new('', $password).Password
    if ($plain -match '[\r\n\x00]') { throw 'Invalid password character.' }
    $certs.Import($bytes, $plain, [X509KeyStorageFlags]::EphemeralKeySet)
    $cert = $certs[0]
    $sha = [Security.Cryptography.HashAlgorithmName]::SHA256
    $now = Get-Date
    if ($certs.Count -ne 1 -or !$cert.HasPrivateKey -or
        $cert.GetCertHashString($sha) -cne $expected -or
        $cert.NotBefore -gt $now -or $cert.NotAfter -le $now) {
        throw 'Expected the current Bear Torrent certificate and private key.'
    }
    # Check every destination before making the first change.
    foreach ($repo in $repositories) { Assert-ReleasePolicy $repo }
    foreach ($repo in $repositories) {
        Set-ReleaseSecret $repo WINDOWS_CERTIFICATE (
            [Convert]::ToBase64String($bytes)
        )
        Set-ReleaseSecret $repo WINDOWS_CERTIFICATE_PASSWORD $plain
        Write-Host "Configured xTheBearx/$repo (release)."
    }
} finally {
    foreach ($cert in $certs) { $cert.Dispose() }
    $plain = $null
    $password.Dispose()
    [Array]::Clear($bytes, 0, $bytes.Length)
}
