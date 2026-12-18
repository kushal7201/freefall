# Builds Freefall.exe with the C# compiler that is part of Windows (C# 5, WPF
# on .NET Framework 4.8). Nothing is downloaded or installed.
#
#   powershell -File clients\windows\app\build.ps1 [-Out DIR] [-NoOverlay] [-Home DIR]
#
# -Out DIR     where Freefall.exe goes (default clients\windows\packaging\out\app).
#              The engine belongs next to it: DIR\bin\freefall-windows.exe.
# -NoOverlay   leaves the Overlay folder out: no companion on the screen.
# -Home DIR    for a copy that is kept elsewhere, on the desktop for one: it
#              starts Freefall.exe in DIR when its engine is not next to it.
param(
    [string]$Out = (Join-Path $PSScriptRoot '..\packaging\out\app'),
    [switch]$NoOverlay,
    [Alias('Home')][string]$InstalledIn = ''
)
$ErrorActionPreference = 'Stop'
$app = $PSScriptRoot
$framework = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319'
$csc = Join-Path $framework 'csc.exe'
if (-not (Test-Path $csc)) { throw "No C# compiler at $csc. .NET Framework 4.8 is part of Windows 10 1903 and later." }

if (-not [System.IO.Path]::IsPathRooted($Out)) { $Out = Join-Path (Get-Location).Path $Out }
$Out = [System.IO.Path]::GetFullPath($Out)
New-Item -ItemType Directory -Force $Out | Out-Null

# One version for everything: the one of the Rust clients.
$cargo = Get-Content (Join-Path $app '..\..\Cargo.toml') -Raw
if ($cargo -notmatch '(?ms)^\[workspace\.package\].*?^version\s*=\s*"(\d+\.\d+\.\d+)') { throw 'No version in clients\Cargo.toml' }
$version = $Matches[1]

$sources = @(Get-ChildItem $app -Filter *.cs | Sort-Object Name | ForEach-Object { $_.FullName })
$overlay = @()
if (-not $NoOverlay -and (Test-Path (Join-Path $app 'Overlay'))) {
    # Only the folder itself: Overlay\Demo is a program of its own.
    $overlay = @(Get-ChildItem (Join-Path $app 'Overlay') -Filter *.cs | Sort-Object Name | ForEach-Object { $_.FullName })
}

$work = Join-Path ([System.IO.Path]::GetTempPath()) ('freefall-build-' + [System.Diagnostics.Process]::GetCurrentProcess().Id)
New-Item -ItemType Directory -Force $work | Out-Null
try {
    # TargetFramework turns on what 4.8 added: one scale per monitor, live regions for screen readers.
    $info = Join-Path $work 'AssemblyInfo.cs'
    @"
using System.Reflection;
[assembly: AssemblyTitle("Freefall")]
[assembly: AssemblyProduct("Freefall")]
[assembly: AssemblyDescription("Freefall")]
[assembly: AssemblyCompany("Freefall")]
[assembly: AssemblyVersion("$version.0")]
[assembly: AssemblyFileVersion("$version.0")]
[assembly: AssemblyInformationalVersion("$version")]
[assembly: System.Runtime.InteropServices.ComVisible(false)]
[assembly: System.Runtime.Versioning.TargetFramework(".NETFramework,Version=v4.8", FrameworkDisplayName = ".NET Framework 4.8")]
"@ | Set-Content -Path $info -Encoding UTF8

    $exe = Join-Path $work 'Freefall.exe'
    $lines = @('/nologo', '/target:winexe', '/platform:anycpu', '/optimize+', '/debug-', '/warn:4', '/warnaserror+', '/main:Freefall.App.Program', '/codepage:65001', '/utf8output',
        "/out:`"$exe`"", "/win32icon:`"$(Join-Path $app 'Freefall.ico')`"", "/win32manifest:`"$(Join-Path $app 'app.manifest')`"")
    if ($overlay.Count -gt 0) { $lines += '/define:OVERLAY' }
    foreach ($name in 'Styles.xaml', 'help.json', 'models.json', 'Freefall.ico') {
        $lines += "/resource:`"$(Join-Path $app $name)`",Freefall.$name"
    }
    if ($InstalledIn) {
        $text = Join-Path $work 'home.txt'
        [System.IO.File]::WriteAllText($text, $InstalledIn)
        $lines += "/resource:`"$text`",Freefall.home"
    }
    foreach ($name in 'WPF\WindowsBase.dll', 'WPF\PresentationCore.dll', 'WPF\PresentationFramework.dll', 'WPF\UIAutomationTypes.dll',
        'WPF\UIAutomationProvider.dll', 'WPF\System.Speech.dll', 'System.Xaml.dll', 'System.dll', 'System.Core.dll', 'System.Drawing.dll',
        'System.Windows.Forms.dll', 'System.Web.Extensions.dll', 'System.Xml.dll') {
        $lines += "/reference:`"$(Join-Path $framework $name)`""
    }
    foreach ($s in $sources + $overlay + $info) { $lines += "`"$s`"" }
    $response = Join-Path $work 'csc.rsp'
    $lines | Set-Content -Path $response -Encoding UTF8
    $output = & $csc /noconfig "@$response"
    $code = $LASTEXITCODE
    if ($output) { $output | ForEach-Object { Write-Host $_ } }
    if ($code -ne 0) { Write-Host "Freefall.exe was not built."; exit 1 }
    Copy-Item $exe (Join-Path $Out 'Freefall.exe') -Force
}
finally { Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue }

$size = (Get-Item (Join-Path $Out 'Freefall.exe')).Length
$with = if ($overlay.Count -gt 0) { "with the overlay" } else { "without the overlay" }
Write-Host "Freefall $version, $with, $([int]($size / 1KB)) KB: $(Join-Path $Out 'Freefall.exe')"
