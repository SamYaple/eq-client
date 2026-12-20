# Inspect the linked executable without running it. Pass the validated release
# version without its leading v, for example 0.1.0.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Executable,
    [Parameter(Mandatory)][ValidatePattern('^[0-9]+\.[0-9]+\.[0-9]+$')][string]$Version
)

$ErrorActionPreference = 'Stop'
$file = Get-Item -LiteralPath $Executable
$info = [System.Diagnostics.FileVersionInfo]::GetVersionInfo($file.FullName)
foreach ($field in 'FileVersion', 'ProductVersion') {
    if ($info.$field -cne $Version) {
        throw "$field is '$($info.$field)', expected '$Version'"
    }
    $raw = $field + 'Raw'
    if ($info.$raw -ne [version]"$Version.0") {
        throw "$raw is '$($info.$raw)', expected '$Version.0'"
    }
}
Write-Output "Verified Windows file and product versions $Version ($Version.0)"
