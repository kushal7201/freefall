# Builds and runs the on-screen layer's demo: pictures of every state, then the
# self-test. Windows PowerShell 5.1 and the compiler that is part of Windows;
# nothing is downloaded, installed or shown on a display.
#
#   powershell -ExecutionPolicy Bypass -File build.ps1                 pictures and self-test
#   powershell -ExecutionPolicy Bypass -File build.ps1 -Idle 20        also processor time over 20 s
#   powershell -ExecutionPolicy Bypass -File build.ps1 -Out C:\some\folder
#
# Exits 1 when it does not compile or a check fails.

param(
    [string]$Out = (Join-Path $env:TEMP 'freefall-overlay-demo'),
    [int]$Idle = 0
)

$ErrorActionPreference = 'Stop'
$net = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319'
$overlay = Split-Path -Parent $PSScriptRoot
$app = Split-Path -Parent $overlay
$exe = Join-Path $Out 'OverlayDemo.exe'
New-Item -ItemType Directory -Force -Path $Out | Out-Null

$arguments = @('/nologo', '/target:exe', '/platform:x64', '/optimize+', '/warn:4', '/warnaserror+', "/out:$exe")
foreach ($name in 'WPF\WindowsBase.dll', 'WPF\PresentationCore.dll', 'WPF\PresentationFramework.dll', 'System.Xaml.dll') {
    $arguments += '/reference:' + (Join-Path $net $name)
}
$arguments += (Join-Path $app 'Contract.cs')
$arguments += (Join-Path $overlay '*.cs')
$arguments += (Join-Path $PSScriptRoot '*.cs')
& (Join-Path $net 'csc.exe') $arguments
if ($LASTEXITCODE -ne 0) { Write-Host 'It does not compile.'; exit 1 }

$shots = Join-Path $Out 'shots'
& $exe --shots $shots
if ($LASTEXITCODE -ne 0) { Write-Host 'No pictures.'; exit 1 }
& $exe --selftest
$result = $LASTEXITCODE
if ($Idle -gt 0) { & $exe --idle $Idle }
exit $result
