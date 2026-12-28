<#
.SYNOPSIS
Makes the signed list that tells the setup and the Games program of a new version.

.DESCRIPTION
Run it last, when both programs lie finished in -Folder under the names of their release:
  Scorpions-Rebar-<version>-Games.exe
  Scorpions-Rebar-<version>-Setup.exe
It writes Scorpions-Rebar-Update.txt beside them: the version, the size and SHA-256 of both, and the
signature of the project's key over that. The list goes into the release together with the programs, and
the programs people have take a new version only if its list is signed and its file is the one named there.

The private key stays in -KeyFolder: it is only read, and only by openssl.

.PARAMETER KeyFolder
The folder with scorpions-rebar.key (private).

.PARAMETER Folder
Where the two programs are, and where the list goes. dist, if not given.

.PARAMETER Version
The one in Cargo.toml, if not given.

.PARAMETER Certificate
The public half that must fit the key. The published one, if not given; tests take one of their own.

.EXAMPLE
.\secure-boot\make-update.ps1 -KeyFolder E:\keys\scorpions-rebar-signing
#>
param(
    [Parameter(Mandatory = $true)][string]$KeyFolder,
    [string]$Folder,
    [string]$Version,
    [string]$Certificate
)

$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
if (-not $Folder) { $Folder = Join-Path $repo 'dist' }
if (-not $Certificate) { $Certificate = Join-Path $PSScriptRoot 'scorpions-rebar.cer' }
if (-not $Version) { $Version = (Select-String -Path (Join-Path $repo 'Cargo.toml') -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value }
if ($Version -notmatch '^\d+\.\d+\.\d+$') { throw "not a version the programs understand: $Version" }

$key = Join-Path $KeyFolder 'scorpions-rebar.key'
if (-not (Test-Path $key)) { throw "missing: $key" }
$openssl = (Get-Command openssl.exe -ErrorAction SilentlyContinue | Select-Object -First 1).Source
if (-not $openssl) { $openssl = "$env:ProgramFiles\Git\mingw64\bin\openssl.exe", "$env:ProgramFiles\Git\usr\bin\openssl.exe" | Where-Object { Test-Path $_ } | Select-Object -First 1 }
if (-not $openssl) { throw 'openssl.exe not found' }

$text = "Scorpion's Rebar update 1`nversion $Version`n"
foreach ($program in 'Games', 'Setup') {
    $file = Join-Path $Folder "Scorpions-Rebar-$Version-$program.exe"
    # It must be that version itself: its own number stands in its file.
    $own = (Get-Item $file).VersionInfo.ProductVersion
    if ($own -ne $Version) { throw "$file says it is version $own" }
    $text += '{0} {1} {2}' -f $program, (Get-Item $file).Length, (Get-FileHash $file -Algorithm SHA256).Hash.ToLower()
    $text += "`n"
}

$temp = Join-Path ([IO.Path]::GetTempPath()) ('rebar-list-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory $temp | Out-Null
try {
    $plain = Join-Path $temp 'list'
    $signature = Join-Path $temp 'signature'
    $bytes = [Text.Encoding]::ASCII.GetBytes($text)
    [IO.File]::WriteAllBytes($plain, $bytes)
    & $openssl dgst -sha256 -sign $key -out $signature $plain
    if ($LASTEXITCODE -ne 0) { throw "openssl failed ($LASTEXITCODE)" }
    $signed = [IO.File]::ReadAllBytes($signature)
} finally {
    Remove-Item $temp -Recurse -Force -ErrorAction SilentlyContinue
}

# The public half that the programs carry must say yes to it.
$public = [Security.Cryptography.X509Certificates.RSACertificateExtensions]::GetRSAPublicKey(
    (New-Object Security.Cryptography.X509Certificates.X509Certificate2 $Certificate))
if (-not $public.VerifyData($bytes, $signed, [Security.Cryptography.HashAlgorithmName]::SHA256, [Security.Cryptography.RSASignaturePadding]::Pkcs1)) {
    throw "the key does not fit $Certificate"
}
$text += 'signature ' + (-join ($signed | ForEach-Object { $_.ToString('x2') })) + "`n"
$list = Join-Path $Folder 'Scorpions-Rebar-Update.txt'
[IO.File]::WriteAllBytes($list, [Text.Encoding]::ASCII.GetBytes($text))
"$list, version $Version"
