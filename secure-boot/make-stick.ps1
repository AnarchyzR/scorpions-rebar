<#
.SYNOPSIS
Builds both sticks of Scorpion's Rebar: dist\stick (Secure Boot off) and dist\stick-secure-boot.

.DESCRIPTION
Both hold Scorpions-Rebar-Games.exe, the window for the games in Windows.
The Secure Boot stick starts through Fedora's shim, which Microsoft signed; shim starts this program once the
person at the PC has approved the project's key in shim's key manager. On that stick:
  EFI\BOOT\BOOTX64.EFI   Fedora's shim 16.1, unchanged
  EFI\BOOT\mmx64.efi     Fedora's key manager (MokManager), unchanged
  EFI\BOOT\grubx64.efi   this program, signed with the project's key (shim starts that name)
  scorpions-rebar.cer    the project's public key: the file to approve
No fbx64.efi: with it, shim would write boot entries into the PC.

Without -KeyFolder it takes the project's signature from signature.txt beside this script. That is how GitHub
builds the releases: the start program comes out the same on every PC, so a signature made where the key is
fits it there too, and the key never leaves home. A start program from any other source is refused.

The private key stays in -KeyFolder. It never enters the repository, the stick or a zip; signing
uses a copy in a temporary folder that is deleted at the end.

.PARAMETER KeyFolder
The folder with scorpions-rebar.key (private) and scorpions-rebar.crt.

.PARAMETER SaveSignature
Writes the signature into signature.txt, for the next release. Only with the project's key.

.PARAMETER OwnKey
For a build with a key of your own, as build.ps1 makes it: the stick then carries your public key and its
fingerprint. Without this, only the project's key is taken, so that no release is signed with another one.

.EXAMPLE
.\secure-boot\make-stick.ps1 -KeyFolder E:\keys\scorpions-rebar-signing -SaveSignature
#>
param([string]$KeyFolder, [switch]$OwnKey, [switch]$SaveSignature)

$ErrorActionPreference = 'Stop'
$here = $PSScriptRoot
$repo = Split-Path -Parent $here
$out = Join-Path $repo 'dist\stick-secure-boot'

# Fedora 45's shim 16.1-1 and its key manager, checked by SHA-256. Microsoft signed this shim
# twice (UEFI CA 2011 and UEFI CA 2023), so it starts on older and newer PCs alike.
$fedora = 'https://dl.fedoraproject.org/pub/fedora/linux/releases/45/Everything/x86_64/os/EFI/BOOT'
$pinned = [ordered]@{
    'BOOTX64.EFI' = '351E131D3C4A636704E9CAE7D1296BAF8A05BECA9922CFEBBFA48933C9BF1AD3'
    'mmx64.efi'   = 'ED4442FA88CCCBA3A9E6A32D21A8F4C56BF5AAB184F1FB9AADDE8D3A9D04DC27'
}

function Find-Tool([string]$name, [string[]]$also) {
    $c = Get-Command $name -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($c) { return $c.Source }
    foreach ($p in $also) { if ($p -and (Test-Path $p)) { return $p } }
    throw "$name not found"
}

function Invoke-Tool([string]$exe, [string[]]$arguments) {
    & $exe @arguments
    if ($LASTEXITCODE -ne 0) { throw "$(Split-Path -Leaf $exe) failed ($LASTEXITCODE)" }
}

# The program with a signature behind it, as signtool writes it: its place and length in the header, and the
# header's checksum.
function Join-Signature([byte[]]$program, [byte[]]$signature) {
    $start = [int][Math]::Ceiling($program.Length / 8) * 8
    $length = [int][Math]::Ceiling((8 + $signature.Length) / 8) * 8
    $all = New-Object byte[] ($start + $length)
    $program.CopyTo($all, 0)
    [BitConverter]::GetBytes([uint32]$length).CopyTo($all, $start)
    [BitConverter]::GetBytes([uint16]0x0200).CopyTo($all, $start + 4)
    [BitConverter]::GetBytes([uint16]0x0002).CopyTo($all, $start + 6)
    $signature.CopyTo($all, $start + 8)
    $header = [BitConverter]::ToInt32($all, 60) + 24
    [BitConverter]::GetBytes([uint32]$start).CopyTo($all, $header + 144)
    [BitConverter]::GetBytes([uint32]$length).CopyTo($all, $header + 148)
    [BitConverter]::GetBytes([uint32]0).CopyTo($all, $header + 64)
    [uint64]$sum = 0
    for ($i = 0; $i -lt $all.Length; $i += 2) { $sum += [uint32]$all[$i] + 256 * [uint32]$all[$i + 1] }
    while ($sum -gt 0xffff) { $sum = ($sum -band 0xffff) + ($sum -shr 16) }
    [BitConverter]::GetBytes([uint32]($sum + $all.Length)).CopyTo($all, $header + 64)
    , $all
}

# The signature in a signed program, without its header and the zeros after it.
function Get-Signature([byte[]]$program) {
    $header = [BitConverter]::ToInt32($program, 60) + 24
    $at = [BitConverter]::ToInt32($program, $header + 144) + 8
    if ($program[$at] -ne 0x30 -or $program[$at + 1] -ne 0x82) { throw 'no signature found in the signed program' }
    $length = 4 + 256 * $program[$at + 2] + $program[$at + 3]
    , [byte[]]$program[$at..($at + $length - 1)]
}

$published = New-Object System.Security.Cryptography.X509Certificates.X509Certificate2 (Join-Path $here 'scorpions-rebar.cer')
$note = Join-Path $here 'signature.txt'
if ($KeyFolder) {
    $openssl = Find-Tool 'openssl.exe' @("$env:ProgramFiles\Git\mingw64\bin\openssl.exe", "$env:ProgramFiles\Git\usr\bin\openssl.exe")
    $kits = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits\10\bin'
    $newest = Get-ChildItem $kits -Directory -ErrorAction SilentlyContinue |
        Where-Object { $_.Name -match '^\d+(\.\d+){3}$' -and (Test-Path (Join-Path $_.FullName 'x64\signtool.exe')) } |
        Sort-Object { [version]$_.Name } | Select-Object -Last 1
    $signtool = Find-Tool 'signtool.exe' @($(if ($newest) { Join-Path $newest.FullName 'x64\signtool.exe' }))

    # The key: its certificate must be the one published in this folder.
    $key = Join-Path $KeyFolder 'scorpions-rebar.key'
    $crt = Join-Path $KeyFolder 'scorpions-rebar.crt'
    foreach ($f in $key, $crt) { if (-not (Test-Path $f)) { throw "missing: $f" } }
    $given = New-Object System.Security.Cryptography.X509Certificates.X509Certificate2 $crt
    $ours = $given.Thumbprint -eq $published.Thumbprint
    if (-not $ours -and -not $OwnKey) { throw "the key's certificate is not secure-boot\scorpions-rebar.cer" }
    if ($ours -and $OwnKey) { throw "this is the project's key, not one of your own" }
    if ($SaveSignature -and -not $ours) { throw 'signature.txt is for the project''s key only' }
} else {
    if ($OwnKey -or $SaveSignature) { throw 'that needs -KeyFolder' }
    if (-not (Test-Path $note)) { throw "missing: $note" }
    $given = $published
}

# Fedora's files, fetched once into target\fedora-shim and checked every time.
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
$cache = Join-Path $repo 'target\fedora-shim'
New-Item -ItemType Directory -Force $cache | Out-Null
foreach ($name in $pinned.Keys) {
    $file = Join-Path $cache $name
    if (-not (Test-Path $file) -or (Get-FileHash $file -Algorithm SHA256).Hash -ne $pinned[$name]) {
        # Under its own name: PowerShell calls itself a browser, and Fedora sends browsers a page to click
        # through instead of the file.
        Invoke-WebRequest -UseBasicParsing -UserAgent 'make-stick/1.0' -Uri "$fedora/$name" -OutFile $file
    }
    if ((Get-FileHash $file -Algorithm SHA256).Hash -ne $pinned[$name]) { throw "$name from Fedora is not the expected file" }
}

# The program, built as always; shim needs its .sbat section. And the window for the games.
Push-Location $repo
try { Invoke-Tool 'cargo' @('build', '--release', '--target', 'x86_64-unknown-uefi') } finally { Pop-Location }
Push-Location (Join-Path $repo 'games')
try { Invoke-Tool 'cargo' @('build', '--release') } finally { Pop-Location }
$games = Join-Path $repo 'games\target\release\scorpions-rebar-games.exe'
$built = Join-Path $repo 'target\x86_64-unknown-uefi\release\scorpions-rebar.efi'
$text = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes($built))
if (-not $text.Contains("sbat,1,SBAT Version,sbat,1,")) { throw "the program has no .sbat section" }

# Signed in a temporary folder: a passwordless .pfx made from the key, deleted right after.
$temp = Join-Path ([IO.Path]::GetTempPath()) ('rebar-sign-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory $temp | Out-Null
$signed = Join-Path $temp 'grubx64.efi'
try {
    $hash = (Get-FileHash $built -Algorithm SHA256).Hash.ToLower()
    if ($KeyFolder) {
        $pfx = Join-Path $temp 'key.pfx'
        Invoke-Tool $openssl @('pkcs12', '-export', '-inkey', $key, '-in', $crt, '-out', $pfx, '-passout', 'pass:',
            '-keypbe', 'PBE-SHA1-3DES', '-certpbe', 'PBE-SHA1-3DES', '-macalg', 'sha1')
        Copy-Item $built $signed
        Invoke-Tool $signtool @('sign', '/q', '/fd', 'sha256', '/f', $pfx, $signed)
        Remove-Item $pfx -Force
    } else {
        $said = @{}
        foreach ($line in [IO.File]::ReadAllLines($note)) { if ($line -match '^(\w+) (\S+)$') { $said[$matches[1]] = $matches[2] } }
        if ($said.sha256 -ne $hash) {
            throw "this start program ($hash) is not the one the project signed ($($said.sha256)). For a build with a key of your own, use build.ps1"
        }
        [IO.File]::WriteAllBytes($signed, (Join-Signature ([IO.File]::ReadAllBytes($built)) ([Convert]::FromBase64String($said.signature))))
    }

    # Windows checks the signature too: it must be ours and match the file. The key is not one
    # Windows trusts, so "not trusted" is expected; a wrong hash or signer is not.
    $sig = Get-AuthenticodeSignature -FilePath $signed
    if (-not $sig.SignerCertificate -or $sig.SignerCertificate.Thumbprint -ne $given.Thumbprint) { throw "not signed with the given key" }
    if ($sig.Status -in @('HashMismatch', 'NotSigned', 'Incompatible', 'NotSupportedFileFormat')) { throw "signature: $($sig.Status)" }

    if ($SaveSignature) {
        # Put back behind the program, it must give the signed file again, byte by byte.
        $whole = [IO.File]::ReadAllBytes($signed)
        $signature = Get-Signature $whole
        $again = Join-Signature ([IO.File]::ReadAllBytes($built)) $signature
        if ([Convert]::ToBase64String($again) -ne [Convert]::ToBase64String($whole)) { throw 'the signature does not go back behind the program as it was' }
        $number = (Select-String -Path (Join-Path $repo 'Cargo.toml') -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
        $text = "# The project's signature for the start program of this version, made by make-stick.ps1 -SaveSignature`n" +
            "# where the private key is. GitHub builds the same program from the source and puts this behind it.`n" +
            "version $number`nsha256 $hash`nsignature $([Convert]::ToBase64String($signature))`n"
        [IO.File]::WriteAllText($note, $text, (New-Object Text.ASCIIEncoding))
        "$note, version $number"
    }

    if (Test-Path $out) { Remove-Item $out -Recurse -Force }
    $boot = Join-Path $out 'EFI\BOOT'
    New-Item -ItemType Directory -Force $boot | Out-Null
    Copy-Item (Join-Path $cache 'BOOTX64.EFI') (Join-Path $boot 'BOOTX64.EFI')
    Copy-Item (Join-Path $cache 'mmx64.efi') (Join-Path $boot 'mmx64.efi')
    Copy-Item $signed (Join-Path $boot 'grubx64.efi')
} finally {
    Remove-Item $temp -Recurse -Force -ErrorAction SilentlyContinue
}
[IO.File]::WriteAllBytes((Join-Path $out 'scorpions-rebar.cer'), $given.RawData)
Copy-Item (Join-Path $here 'SHIM LICENCES.txt') $out
$plain = Join-Path $repo 'dist\stick'
if (Test-Path $plain) { Remove-Item $plain -Recurse -Force }
New-Item -ItemType Directory -Force (Join-Path $plain 'EFI\BOOT') | Out-Null
Copy-Item $built (Join-Path $plain 'EFI\BOOT\BOOTX64.EFI')
# READ ME FIRST.txt names the key to approve: two lines of ten bytes, as the blue screen shows them.
$lines = foreach ($c in $published, $given) {
    $hex = ($c.Thumbprint.ToLower() -replace '(..)(?!$)', '$1 ')
    , @($hex.Substring(0, 29), $hex.Substring(30))
}
$version = (Select-String -Path (Join-Path $repo 'Cargo.toml') -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
foreach ($stick in @($plain, (Join-Path $repo 'stick')), @($out, $here)) {
    Copy-Item (Join-Path $repo 'LICENSE.md') $stick[0]
    Copy-Item $games (Join-Path $stick[0] 'Scorpions-Rebar-Games.exe')
    $readme = [IO.File]::ReadAllText((Join-Path $stick[1] 'READ ME FIRST.txt')).Replace('{VERSION}', $version)
    if ($stick[0] -eq $out) {
        foreach ($i in 0, 1) {
            if (-not $readme.Contains($lines[0][$i])) { throw "secure-boot\READ ME FIRST.txt does not name the project's key" }
            $readme = $readme.Replace($lines[0][$i], $lines[1][$i])
        }
    }
    [IO.File]::WriteAllText((Join-Path $stick[0] 'READ ME FIRST.txt'), $readme, (New-Object Text.ASCIIEncoding))
    "$($stick[0]), version $version"
    Get-ChildItem $stick[0] -Recurse -File | ForEach-Object {
        '  {0,-28} {1,9} bytes  {2}' -f $_.FullName.Substring($stick[0].Length + 1), $_.Length, (Get-FileHash $_.FullName -Algorithm SHA256).Hash
    }
}
