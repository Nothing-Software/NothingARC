param(
    [Parameter(Mandatory)] [string] $Stage,
    [Parameter(Mandatory)] [ValidateSet('x64', 'arm64')] [string] $Arch,
    [string] $Cache
)

$ErrorActionPreference = 'Stop'
$release = Get-Content -Raw -LiteralPath (Join-Path $PSScriptRoot '../../../scripts/arc-codex.json') | ConvertFrom-Json
$target = $release.targets."windows-$Arch"
$version = "rust-v$($release.version)"
$triple = $target.triple
$asset = "$($release.variant)-package-$triple.tar.zst"
$digest = $target.sha256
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
$license = Get-VerifiedFile 'LICENSE' "https://raw.githubusercontent.com/openai/codex/$version/LICENSE" $release.license
$notice = Get-VerifiedFile 'NOTICE' "https://raw.githubusercontent.com/openai/codex/$version/NOTICE" $release.notice
$incoming = Join-Path $stagePath "arc-quota-stage-$([guid]::NewGuid().ToString('N'))"
New-Item -ItemType Directory -Path $incoming | Out-Null
& "$env:SystemRoot\System32\tar.exe" -xf $archive -C $incoming
if ($LASTEXITCODE -ne 0) { throw 'Could not extract the verified App Server package.' }
$manifest = Get-Content -Raw -LiteralPath (Join-Path $incoming 'codex-package.json') | ConvertFrom-Json
if ($manifest.entrypoint -ne 'bin/codex-app-server.exe' -or
    $manifest.version -ne $release.version -or $manifest.target -ne $triple -or
    $manifest.variant -ne $release.variant -or
    -not (Test-Path -LiteralPath (Join-Path $incoming 'bin/codex-app-server.exe') -PathType Leaf)) {
    throw 'Unexpected App Server package layout.'
}
Copy-Item -LiteralPath $license,$notice -Destination $incoming
Move-Item -LiteralPath $incoming -Destination $destination
