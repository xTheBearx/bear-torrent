# Create a Windows signing key and save it in the release environment.
# Run once on your own PC. GitHub holds the only copy unless you use -Backup.
param(
    [string]$Name = 'xTheBearx', # Shown by Windows as the publisher.
    [string]$Repository = 'xTheBearx/bear-torrent',
    [int]$Years = 5,
    [string]$Backup # Also save the key to this .pfx file. Keep it private.
)
$ErrorActionPreference = 'Stop'
$rsa = [Security.Cryptography.RSA]::Create(3072)
$request = [Security.Cryptography.X509Certificates.CertificateRequest]::new(
    "CN=$Name", $rsa, [Security.Cryptography.HashAlgorithmName]::SHA256,
    [Security.Cryptography.RSASignaturePadding]::Pkcs1)
# The certificate can sign programs and nothing else, such as websites.
$uses = [Security.Cryptography.OidCollection]::new()
[void]$uses.Add([Security.Cryptography.Oid]::new('1.3.6.1.5.5.7.3.3'))
$x509 = 'Security.Cryptography.X509Certificates'
$basic = "$x509.X509BasicConstraintsExtension"
$usage = "$x509.X509KeyUsageExtension"
$enhanced = "$x509.X509EnhancedKeyUsageExtension"
$extensions = $request.CertificateExtensions
$extensions.Add((New-Object $basic $false, $false, 0, $true))
$extensions.Add((New-Object $usage 'DigitalSignature', $true))
$extensions.Add((New-Object $enhanced $uses, $true))
$now = [DateTimeOffset]::UtcNow
$certificate = $request.CreateSelfSigned(
    $now.AddDays(-1),
    $now.AddYears($Years)
)

$random = [byte[]]::new(24)
$source = [Security.Cryptography.RandomNumberGenerator]::Create()
$source.GetBytes($random)
$password = [Convert]::ToBase64String($random)
$pfx = $certificate.Export('Pfx', $password)
if ($Backup) {
    $paths = $ExecutionContext.SessionState.Path
    $Backup = $paths.GetUnresolvedProviderPathFromPSPath($Backup)
    if (Test-Path -LiteralPath $Backup) { throw "$Backup already exists" }
    [IO.File]::WriteAllBytes($Backup, $pfx)
}

$page = "https://github.com/$Repository/settings/environments"
try {
    foreach ($secret in @(
            @('WINDOWS_CERTIFICATE', [Convert]::ToBase64String($pfx)),
            @('WINDOWS_CERTIFICATE_PASSWORD', $password))) {
        Set-Clipboard $secret[1]
        Write-Host "`nThe value of $($secret[0]) is on the clipboard."
        Write-Host "Open $page, then the release environment"
        Write-Host ("Name: $($secret[0])   Secret: paste   " +
            'under Environment secrets.')
        [void](Read-Host 'Press Enter when it is saved')
    }
} finally {
    Set-Clipboard ' '
}
if ($Backup) { Write-Host "Backup: $Backup`nIts password: $password" }
Write-Host ("`nDone. The next release is signed by '$Name'. " +
    "Fingerprint: $($certificate.Thumbprint)")
