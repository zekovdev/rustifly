param(
    [Parameter(Mandatory)][string]$Path,
    [Parameter(Mandatory)][ValidatePattern('^[0-9a-fA-F]{40}$')][string]$Thumbprint,
    [string]$SignTool = 'signtool.exe'
)

$ErrorActionPreference = 'Stop'
$file = Get-Item -LiteralPath $Path
if ($file.Extension -notin @('.exe', '.msi')) { throw 'Expected an EXE or MSI' }
$cert = Get-Item -LiteralPath "Cert:\CurrentUser\My\$Thumbprint"
if (!$cert.HasPrivateKey -or $cert.NotAfter -le (Get-Date) -or $cert.Subject -ne 'CN=zekovdev') {
    throw 'Expected a current zekovdev signing certificate with a private key'
}
if ((Get-AuthenticodeSignature -LiteralPath $file.FullName).Status -ne 'NotSigned') {
    throw 'Expected a clean, unsigned build'
}
& $SignTool sign /s My /sha1 $Thumbprint /fd SHA256 /d 'Rustifly by zekovdev' /du 'https://github.com/zekovdev/rustifly' /tr 'http://timestamp.digicert.com' /td SHA256 $file.FullName
if ($LASTEXITCODE) { throw 'Authenticode signing failed' }
$signature = Get-AuthenticodeSignature -LiteralPath $file.FullName
if ($signature.SignerCertificate.Thumbprint -ne $Thumbprint -or !$signature.TimeStamperCertificate -or
    $signature.Status -notin @('Valid', 'NotTrusted', 'UnknownError')) {
    throw 'Missing or unexpected publisher signature or timestamp'
}
$signature | Select-Object Status, StatusMessage, @{Name='Signer'; Expression={$_.SignerCertificate.Subject}}, @{Name='Timestamp'; Expression={$_.TimeStamperCertificate.Subject}}
