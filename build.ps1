<#
.SYNOPSIS
Builds all of Scorpion's Rebar from this source, with a key of your own: nothing from our releases is used.

.DESCRIPTION
It runs the tests, builds everything, and puts into dist\own-build:
  Scorpions-Rebar-Setup.exe   the setup, with both sticks in it
  Scorpions-Rebar-Games.exe   the window for the games
  stick                       the files of the plain stick (Secure Boot off)
  stick-secure-boot           the files of the Secure Boot stick, signed with your key

You need, on Windows 10 or 11:
  Git for Windows             https://git-scm.com/download/win (brings openssl)
  Rust                        https://rustup.rs (it fetches the version in rust-toolchain.toml by itself)
  Microsoft C++ Build Tools   https://visualstudio.microsoft.com/visual-cpp-build-tools/
                              with "Desktop development with C++" (brings the Windows SDK)

The project's private key is not in this repository, and nobody but its owner has it. So the first time, this
makes a key of your own in the folder own-key, which git leaves alone. The first start from your Secure Boot
stick asks you to approve that key: the setup and READ ME FIRST.txt show its fingerprint.
Keep own-key\scorpions-rebar.key to yourself: once you have approved your key, your PC starts whatever is
signed with it.

.PARAMETER KeyFolder
Where your key is, or is made. own-key in this folder, if not given.

.PARAMETER SkipTests
Builds without the tests.

.PARAMETER Release
Builds the files of a release into dist\release, as GitHub does it for each version of this project. No key is
needed or made: the Secure Boot stick gets the project's own signature from secure-boot\signature.txt, and that
fits only the unchanged source of that version.

.EXAMPLE
powershell -ExecutionPolicy Bypass -File build.ps1
#>
param([string]$KeyFolder, [switch]$SkipTests, [switch]$Release)

$ErrorActionPreference = 'Stop'
$repo = $PSScriptRoot
if ($Release -and $KeyFolder) { throw 'a release takes the signature in secure-boot\signature.txt, not a key' }
if (-not $KeyFolder) { $KeyFolder = Join-Path $repo 'own-key' }

function Invoke-In([string]$folder, [string]$exe, [string[]]$arguments) {
    Push-Location $folder
    try { & $exe @arguments; if ($LASTEXITCODE -ne 0) { throw "$(Split-Path -Leaf $exe) $($arguments[0]) failed ($LASTEXITCODE)" } }
    finally { Pop-Location }
}

if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) { throw 'cargo not found: install Rust from https://rustup.rs, then open a new PowerShell' }

# Your own key, once.
$key = Join-Path $KeyFolder 'scorpions-rebar.key'
$crt = Join-Path $KeyFolder 'scorpions-rebar.crt'
if ((Test-Path $key) -ne (Test-Path $crt)) { throw "$KeyFolder has only one half of a key" }
if (-not $Release -and -not (Test-Path $key)) {
    $openssl = (Get-Command openssl.exe -ErrorAction SilentlyContinue | Select-Object -First 1).Source
    if (-not $openssl) { $openssl = "$env:ProgramFiles\Git\mingw64\bin\openssl.exe", "$env:ProgramFiles\Git\usr\bin\openssl.exe" | Where-Object { Test-Path $_ } | Select-Object -First 1 }
    if (-not $openssl) { throw 'openssl.exe not found: install Git for Windows from https://git-scm.com/download/win' }
    New-Item -ItemType Directory -Force $KeyFolder | Out-Null
    $settings = Join-Path $KeyFolder 'key.cnf'
    [IO.File]::WriteAllText($settings, @'
[req]
prompt = no
distinguished_name = name
x509_extensions = use
[name]
O = Own build of Scorpion\'s Rebar
CN = Own Secure Boot key for Scorpion\'s Rebar
[use]
basicConstraints = critical, CA:FALSE
keyUsage = critical, digitalSignature
extendedKeyUsage = codeSigning
subjectKeyIdentifier = hash
'@, (New-Object Text.ASCIIEncoding))
    # openssl tells of its progress on stderr, which PowerShell would take for a failure.
    $ErrorActionPreference = 'Continue'
    & $openssl req -x509 -newkey rsa:3072 -sha256 -nodes -days 36500 -config $settings -keyout $key -out $crt 2>$null
    $failed = $LASTEXITCODE
    $ErrorActionPreference = 'Stop'
    if ($failed) { Remove-Item $key, $crt -ErrorAction SilentlyContinue; throw "openssl could not make a key ($failed)" }
    "Made a key of your own in $KeyFolder"
}

if (-not $SkipTests) {
    Invoke-In $repo 'cargo' @('test', '--target', 'x86_64-pc-windows-msvc')
    Invoke-In (Join-Path $repo 'games') 'cargo' @('test')
}
$sticks = Join-Path $repo 'secure-boot\make-stick.ps1'
if ($Release) { & $sticks } else { & $sticks -KeyFolder $KeyFolder -OwnKey }
# The setup packs both sticks, so it comes after them.
if (-not $SkipTests) { Invoke-In (Join-Path $repo 'setup') 'cargo' @('test') }
Invoke-In (Join-Path $repo 'setup') 'cargo' @('build', '--release')

if ($Release) {
    $version = (Select-String -Path (Join-Path $repo 'Cargo.toml') -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
    $to = Join-Path $repo 'dist\release'
    if (Test-Path $to) { Remove-Item $to -Recurse -Force }
    New-Item -ItemType Directory $to | Out-Null
    $name = Join-Path $to "Scorpions-Rebar-$version"
    Copy-Item (Join-Path $repo 'setup\target\release\scorpions-rebar-setup.exe') "$name-Setup.exe"
    # The programs that people have update themselves to official versions only, and need this one for it.
    if ($version -notmatch '-') { Copy-Item (Join-Path $repo 'games\target\release\scorpions-rebar-games.exe') "$name-Games.exe" }
    Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
    foreach ($pair in @('stick', "$name.zip"), @('stick-secure-boot', "$name-Secure-Boot.zip")) {
        $folder = Join-Path $repo "dist\$($pair[0])"
        $zip = [IO.Compression.ZipFile]::Open($pair[1], 'Create')
        try {
            foreach ($f in Get-ChildItem $folder -Recurse -File | Sort-Object FullName) {
                $inside = $f.FullName.Substring($folder.Length + 1).Replace('\', '/')
                [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, $f.FullName, $inside, 'Optimal') | Out-Null
            }
        } finally { $zip.Dispose() }
    }
    ''
    "Done: $to"
    Get-ChildItem $to | ForEach-Object { '{0}  {1}' -f (Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLower(), $_.Name }
    return
}

$to = Join-Path $repo 'dist\own-build'
if (Test-Path $to) { Remove-Item $to -Recurse -Force }
New-Item -ItemType Directory $to | Out-Null
Copy-Item (Join-Path $repo 'setup\target\release\scorpions-rebar-setup.exe') (Join-Path $to 'Scorpions-Rebar-Setup.exe')
Copy-Item (Join-Path $repo 'games\target\release\scorpions-rebar-games.exe') (Join-Path $to 'Scorpions-Rebar-Games.exe')
foreach ($stick in 'stick', 'stick-secure-boot') { Copy-Item (Join-Path $repo "dist\$stick") $to -Recurse }

$print = (New-Object System.Security.Cryptography.X509Certificates.X509Certificate2 $crt).Thumbprint.ToLower() -replace '(..)(?!$)', '$1 '
''
"Done: $to"
"Your key's fingerprint, to compare when you approve it: $print"
