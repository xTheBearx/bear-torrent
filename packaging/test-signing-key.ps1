# Exercise release provisioning offline with a temporary key and a fake CLI.
#Requires -Version 7.0
using namespace System.Security.Cryptography
using namespace System.Security.Cryptography.X509Certificates

$ErrorActionPreference = 'Stop'
$folder = Join-Path ([IO.Path]::GetTempPath()) ([guid]::NewGuid().ToString())
$null = New-Item -Type Directory -Path $folder
$scriptPath = Join-Path $folder 'set-signing-key.ps1'
Copy-Item (Join-Path $PSScriptRoot 'set-signing-key.ps1') $scriptPath
$pfx = Join-Path $folder 'test only.pfx'
$pin = Join-Path $folder 'Bear-Windows.cer'
$phrase = 'local only $?!'
$events = [Collections.Generic.List[string]]::new()

function Read-Host($Prompt, [switch]$AsSecureString) {
    if (!$AsSecureString) { throw 'Password input would be visible' }
    ConvertTo-SecureString $phrase -AsPlainText -Force
}

function gh {
    $global:LASTEXITCODE = 0
    $command = $args -join ' '
    if ($args[0] -eq 'api') {
        if ($command -notlike 'api --hostname github.com repos/xTheBearx/*') {
            throw 'Wrong API host or owner'
        }
        if ($args[-1] -like '*/environments/release') {
            return '{"deployment_branch_policy":' +
                '{"custom_branch_policies":true}}'
        }
        if ($args[-1] -notlike '*/release/deployment-branch-policies') {
            throw 'Expected policy check'
        }
        $rule = @{ type = 'tag'; name = 'v*' }
        if ($command -like '*/bear-torrent/*') {
            $rule = @{ type = 'branch'; name = 'main' }
            if ($unsafe) { $rule.name = '*' }
        }
        return @{ total_count = 1; branch_policies = @($rule) } | ConvertTo-Json
    }

    $repo = $args[4].Split('/')[-1]
    $name = $args[2]
    $target = "github.com/xTheBearx/$repo"
    if ($command -cne "secret set $name --repo $target --env release") {
        throw 'Unexpected secret arguments'
    }
    if (($input -join '') -cne $expectedValues[$name]) {
        throw 'Wrong standard input'
    }
    $events.Add("$repo/$name")
    if ($failWrite) { $global:LASTEXITCODE = 1 }
}

function Expect-Failure($pattern) {
    try { & $scriptPath -Pfx $pfx -All }
    catch {
        if ($_.Exception.Message -notlike $pattern) { throw }
        return
    }
    throw "Expected failure matching $pattern"
}

function Assert-Targets($names) {
    $expected = foreach ($name in $names) {
        "$name/WINDOWS_CERTIFICATE"
        "$name/WINDOWS_CERTIFICATE_PASSWORD"
    }
    if (($events -join ',') -cne ($expected -join ',')) {
        throw 'Unexpected repositories or secrets'
    }
    $events.Clear()
}

$oldPath = $env:PATH
$oldDebug = $env:GH_DEBUG
$env:PATH = ''
$env:GH_DEBUG = $null
$rsa = [RSA]::Create(2048)
$now = [DateTimeOffset]::UtcNow
$request = [CertificateRequest]::new(
    'CN=Test', $rsa, [HashAlgorithmName]::SHA256, [RSASignaturePadding]::Pkcs1
)
$cert = $request.CreateSelfSigned($now.AddDays(-1), $now.AddDays(1))
try {
    $bytes = $cert.Export([X509ContentType]::Pfx, $phrase)
    $expectedValues = @{
        WINDOWS_CERTIFICATE = [Convert]::ToBase64String($bytes)
        WINDOWS_CERTIFICATE_PASSWORD = $phrase
    }
    [IO.File]::WriteAllBytes($pfx, $bytes)
    [IO.File]::WriteAllText($pin, 'different')
    Expect-Failure 'Expected the current Bear Torrent*'
    [IO.File]::WriteAllBytes($pin, $cert.RawData)
    [IO.File]::WriteAllBytes($pfx, $cert.RawData)
    Expect-Failure 'Expected the current Bear Torrent*'
    [IO.File]::WriteAllBytes($pfx, $bytes)
    $unsafe = $true
    Expect-Failure 'Restrict bear-torrent*'
    if ($events.Count) { throw 'A failed preflight changed secrets' }
    $unsafe = $false
    $failWrite = $true
    Expect-Failure 'Failed to set WINDOWS_CERTIFICATE *'
    if ($events.Count -ne 1) { throw 'Did not stop after a failed write' }
    $events.Clear()
    $failWrite = $false
    & $scriptPath -Pfx $pfx 6>$null
    Assert-Targets 'bear-torrent'
    & $scriptPath -Pfx $pfx -All 6>$null
    Assert-Targets @('bear-player', 'bear-pdf', 'bear-torrent')
} finally {
    $env:PATH = $oldPath
    $env:GH_DEBUG = $oldDebug
    $cert.Dispose()
    $rsa.Dispose()
    Remove-Item -LiteralPath $folder -Recurse -Force
}
