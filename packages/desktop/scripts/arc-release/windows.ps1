param([Parameter(Mandatory)][ValidateSet('x64','arm64')][string] $Arch)

$ErrorActionPreference = 'Stop'
$tool = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\signtool.exe" |
    Sort-Object FullName -Descending | Select-Object -First 1
if (!$tool) { throw 'Windows SDK signing tools are required' }

function Set-ArcSignature([string] $Path) {
    & $tool.FullName sign /sha1 $cert.Thumbprint /fd SHA256 /tr http://timestamp.digicert.com /td SHA256 $Path
    if ($LASTEXITCODE) { throw "Cannot sign $Path" }
    & $tool.FullName verify /pa $Path
    if ($LASTEXITCODE) { throw "Invalid signature on $Path" }
}

$stage = (Resolve-Path 'target/arc-stage/stage').Path
$out = (New-Item -ItemType Directory -Force -Path 'target/arc-release').FullName
$stem = "Nothing-ARC-$env:OPENCODE_RUNE_VERSION-windows-$Arch"
$pfx = Join-Path $env:RUNNER_TEMP 'arc-signing.pfx'
try {
    [IO.File]::WriteAllBytes($pfx, [Convert]::FromBase64String($env:ARC_PFX))
    $password = ConvertTo-SecureString $env:ARC_PFX_PASSWORD -AsPlainText -Force
    $cert = Import-PfxCertificate -FilePath $pfx -Password $password -CertStoreLocation Cert:\CurrentUser\My |
        Where-Object HasPrivateKey | Select-Object -First 1
    if (!$cert -or $cert.GetNameInfo('SimpleName', $false) -cne $env:ARC_WINDOWS_PUBLISHER) {
        throw 'ARC signing publisher does not match the updater'
    }
    Remove-Item Env:ARC_PFX,Env:ARC_PFX_PASSWORD
    Get-ChildItem -LiteralPath $stage -Recurse -File | Where-Object Extension -In '.exe','.dll' |
        ForEach-Object { Set-ArcSignature $_.FullName }
    $entries = @(Get-ChildItem -LiteralPath $stage | Sort-Object Name | ForEach-Object Name)
    $payload = Join-Path $out "$stem.tar.zst"
    & "$env:SystemRoot\System32\tar.exe" --format paxr --zstd -cf $payload -C $stage -- @entries
    if ($LASTEXITCODE) { throw 'Could not pack ARC' }
    & ./apps/installer/scripts/package.ps1 -Arc -Out $out -Arch $Arch -Payload $payload
    Set-ArcSignature (Join-Path $out "$stem-setup.exe")
} finally {
    if ($cert) { Remove-Item -LiteralPath $cert.PSPath -DeleteKey }
    if (Test-Path -LiteralPath $pfx) { Remove-Item -LiteralPath $pfx }
}
