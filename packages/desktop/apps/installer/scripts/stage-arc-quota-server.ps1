param(
    [Parameter(Mandatory)] [string] $Stage,
    [Parameter(Mandatory)] [ValidateSet('x64', 'arm64')] [string] $Arch,
    [string] $Cache
)

$ErrorActionPreference = 'Stop'
$version = 'rust-v0.180.0'
$triple = @{ x64 = 'x86_64-pc-windows-msvc'; arm64 = 'aarch64-pc-windows-msvc' }[$Arch]
$asset = "codex-app-server-package-$triple.tar.zst"
$digest = @{
    x64 = '805BA31F9EC84296D9D7E697D06FEF5DC842C4C3E68CA0A5A8E435E95585B20F'
    arm64 = 'F0E4EB2DB02B5A5811E776E479E0BE6FDEBFDc33E022011BAAD4E908EE61348'
}[$Arch]
$stagePath = (Resolve-Path -LiteralPath $Stage).Path
$destination = Join-Path $stagePath 'arc-quota-server'
if (Test-Path -LiteralPath $destination) { throw 'ARC quota server staging directory already exists.' }
if (-not $Cache) {
    $Cache = Join-Path ([IO.Path]::GetTempPath()) "arc-quota-download-$([guid]::NewGuid().ToString('N'))"
}
New-Item -ItemType Directory -Path $Cache -Force | Out-Null
$cachePath = (Resolve-Path -LiteralPath $Cache).Path

function Get-VerifiedFile([string] $Name, [string] $Url, [string] $Digest) {
    $file = Join-Path $cachePath $Name
    if (-not (Test-Path -LiteralPath $file -PathType Leaf)) {
        $download = "$file.$([guid]::NewGuid().ToString('N')).download"
        & curl.exe --fail --silent --show-error --location --output $download $Url
        if ($LASTEXITCODE -ne 0) { throw "Download failed for $Name." }
        if ((Get-FileHash -LiteralPath $download -Algorithm SHA256).Hash -ne $Digest) {
            throw "SHA-256 mismatch for $Name."
        }
        Move-Item -LiteralPath $download -Destination $file
    }
    if ((Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash -ne $Digest) {
        throw "SHA-256 mismatch for $Name."
    }
    $file
}

$archive = Get-VerifiedFile $asset "https://github.com/openai/codex/releases/download/$version/$asset" $digest
$license = Get-VerifiedFile 'LICENSE' "https://raw.githubusercontent.com/openai/codex/$version/LICENSE" 'D17F227E4DF5DA1600391338865CE0F3055211760A36688F816941D58232D8DC'
$notice = Get-VerifiedFile 'NOTICE' "https://raw.githubusercontent.com/openai/codex/$version/NOTICE" '9D71575ECFD9A843FC1677B0EFB08053C6BA9FD686A0DE1A6F5382FD3C220915'
$incoming = Join-Path $stagePath "arc-quota-stage-$([guid]::NewGuid().ToString('N'))"
New-Item -ItemType Directory -Path $incoming | Out-Null
& "$env:SystemRoot\System32\tar.exe" -xf $archive -C $incoming
if ($LASTEXITCODE -ne 0) { throw 'Could not extract the verified App Server package.' }
$manifest = Get-Content -Raw -LiteralPath (Join-Path $incoming 'codex-package.json') | ConvertFrom-Json
if ($manifest.version -ne $version.Substring(6) -or $manifest.target -ne $triple -or
    $manifest.variant -ne 'codex-app-server' -or
    -not (Test-Path -LiteralPath (Join-Path $incoming 'bin/codex-app-server.exe') -PathType Leaf)) {
    throw 'Unexpected App Server package layout.'
}
Copy-Item -LiteralPath $license,$notice -Destination $incoming
Move-Item -LiteralPath $incoming -Destination $destination
