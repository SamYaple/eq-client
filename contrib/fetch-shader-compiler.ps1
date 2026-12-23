# Fetches Microsoft's newer shader compiler, dxcompiler.dll, for a Windows client to carry, and
# prints its path. Set EQ_CLIENT_SHADER_COMPILER to that path before building:
#
#   $env:EQ_CLIENT_SHADER_COMPILER = ./contrib/fetch-shader-compiler.ps1 -Folder target/shader-compiler
#
# It comes from the NuGet package Microsoft publishes for passing it on. For a new version, change
# both lines here and the section in THIRD-PARTY-NOTICES.md, whose license belongs to the version.
[CmdletBinding()]
param([Parameter(Mandatory)][string]$Folder)

$Version = '1.9.2609.5'
$Sha256 = '73CFA082245918C2CC1EC6740250EB7377E83A757B3B3A3E16E0D71535BFBFC3'

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
Add-Type -AssemblyName System.IO.Compression.FileSystem
$dir = (New-Item -ItemType Directory -Force -Path $Folder).FullName
$package = Join-Path $dir "microsoft.direct3d.dxc.$Version.nupkg"
$dll = Join-Path $dir 'dxcompiler.dll'
if (-not (Test-Path -LiteralPath $package)) {
    $url = "https://api.nuget.org/v3-flatcontainer/microsoft.direct3d.dxc/$Version/microsoft.direct3d.dxc.$Version.nupkg"
    Invoke-WebRequest -Uri $url -OutFile $package -UseBasicParsing
}
$found = (Get-FileHash -LiteralPath $package -Algorithm SHA256).Hash
if ($found -ne $Sha256) { throw "$package has the SHA-256 $found, expected $Sha256" }
$zip = [IO.Compression.ZipFile]::OpenRead($package)
try {
    $entry = $zip.GetEntry('build/native/bin/x64/dxcompiler.dll')
    if (-not $entry) { throw "$package holds no dxcompiler.dll for x64" }
    [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $dll, $true)
} finally {
    $zip.Dispose()
}
Write-Output $dll
