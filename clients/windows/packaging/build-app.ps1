<#
.SYNOPSIS
  Put a Freefall for this PC together from the checkout: one folder that runs.

.DESCRIPTION
  The installer is built by build-msi.ps1. This is for trying changes, and for
  a PC that runs its own build:

    1. the engine, bin\freefall-windows.exe (cargo, release),
    2. the app, Freefall.exe (the C# compiler that is part of Windows),
    3. the brain: a Python with its packages, and this checkout's freefall.

  A Freefall that runs from -Out is asked to close first. Nothing outside -Out
  is changed, except the file -Desktop adds.

.PARAMETER Out
  Where it goes. Default: dist\windows in the checkout.
.PARAMETER Python
  A folder with the python.org embeddable Python 3.13 and the brain's packages
  in Lib\site-packages. Default: the one of an installed Freefall.
.PARAMETER Packages
  A site-packages folder to take the speech packages from (numpy, onnxruntime,
  onnx_asr) when -Python has none: without them there is no speech on this PC.
.PARAMETER Desktop
  Also put a Freefall.exe on the desktop. It starts the one in -Out.
.PARAMETER DebugBuild
  The engine as `cargo build` makes it: built sooner, runs slower.

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File clients\windows\packaging\build-app.ps1 -Desktop
#>
param(
  [string] $Out = "",
  [string] $Python = "",
  [string] $Packages = "",
  [switch] $Desktop,
  [switch] $DebugBuild
)
$ErrorActionPreference = "Stop"
Set-StrictMode -Version Latest

$Here = $PSScriptRoot
$Root = (Resolve-Path -LiteralPath (Join-Path $Here "..\..\..")).Path
if (-not $Out) { $Out = Join-Path $Root "dist\windows" }
if (-not [IO.Path]::IsPathRooted($Out)) { $Out = Join-Path (Get-Location).Path $Out }
$Out = [IO.Path]::GetFullPath($Out).TrimEnd('\')
if (-not $Python) { $Python = Join-Path $env:ProgramFiles "Freefall\brain\python" }
$Site = Join-Path $Out "brain\python\Lib\site-packages"

# robocopy: 0 to 7 is success. /MIR only ever on a folder below -Out that this
# script makes.
function Copy-Folder([string] $From, [string] $To, [string[]] $More = @()) {
  & robocopy $From $To /E /NFL /NDL /NJH /NJS /NP /R:2 /W:1 /XD __pycache__ @More | Out-Null
  if ($LASTEXITCODE -gt 7) { throw "copying $From failed (robocopy $LASTEXITCODE)" }
  $global:LASTEXITCODE = 0
}

Write-Host "1/3 the engine"
$Kind = if ($DebugBuild) { "debug" } else { "release" }
$Cargo = @("build", "-p", "freefall-windows", "--bin", "freefall-windows", "--manifest-path", (Join-Path $Root "clients\Cargo.toml"))
if (-not $DebugBuild) { $Cargo += "--release" }
& cargo @Cargo
if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
$Target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $Root "clients\target" }

# One that runs from this folder keeps its files: it closes as with Quit.
$Running = @(Get-Process Freefall, freefall-windows -ErrorAction SilentlyContinue | Where-Object { $_.Path -and $_.Path.StartsWith("$Out\", [StringComparison]::OrdinalIgnoreCase) })
if ($Running) {
  Write-Host "    closing the Freefall that runs from $Out"
  $Running | Stop-Process -Force -Confirm:$false -ErrorAction SilentlyContinue
  $Running | Wait-Process -Timeout 10 -ErrorAction SilentlyContinue
}
New-Item -ItemType Directory -Force -Path (Join-Path $Out "bin"), (Join-Path $Out "brain") | Out-Null
# Windows lets go of the file of a program a moment after it has ended.
for ($Try = 1; ; $Try++) {
  try {
    Copy-Item -LiteralPath (Join-Path $Target "$Kind\freefall-windows.exe") -Destination (Join-Path $Out "bin") -Force
    break
  } catch [IO.IOException] {
    if ($Try -ge 20) { throw }
    Start-Sleep -Milliseconds 500
  }
}

Write-Host "2/3 the app"
& powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $Here "..\app\build.ps1") -Out $Out
if ($LASTEXITCODE -ne 0) { throw "Freefall.exe was not built" }

Write-Host "3/3 the brain"
if (-not (Test-Path -LiteralPath (Join-Path $Out "brain\python\python.exe"))) {
  if (-not (Test-Path -LiteralPath (Join-Path $Python "python.exe"))) {
    throw "No Python at $Python. Install Freefall's MSI once, or name a folder with -Python (see Get-Help)."
  }
  Copy-Folder $Python (Join-Path $Out "brain\python")
}
if ($Packages) {
  foreach ($Item in @(Get-ChildItem -LiteralPath $Packages -Directory | Where-Object { $_.Name -match '^(numpy|onnxruntime|onnx_asr)(\.libs|-[\d.]+\.dist-info)?$' })) {
    if (-not (Test-Path -LiteralPath (Join-Path $Site $Item.Name))) { Copy-Folder $Item.FullName (Join-Path $Site $Item.Name) }
  }
}
$Brain = Join-Path $Site "freefall"
if (Test-Path -LiteralPath $Brain) { Remove-Item -LiteralPath $Brain -Recurse -Force }
Copy-Folder (Join-Path $Root "src\freefall") $Brain
Copy-Item -LiteralPath (Join-Path $Root "LICENSE") -Destination (Join-Path $Out "LICENSE.txt") -Force
# Compiled ahead: the first start reads no source, and the app never writes
# into its own folder.
$Exe = Join-Path $Out "brain\python\python.exe"
& $Exe -I -B -m compileall -q -f --invalidation-mode unchecked-hash $Brain
if ($LASTEXITCODE -ne 0) { throw "the brain does not compile" }
& $Exe -I -B -c "import freefall.cli, freefall.server; print('    brain ok')"
if ($LASTEXITCODE -ne 0) { throw "the brain does not start" }

if ($Desktop) {
  $Icon = [Environment]::GetFolderPath("Desktop")
  & powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $Here "..\app\build.ps1") -Out $Icon -Home $Out
  if ($LASTEXITCODE -ne 0) { throw "the file for the desktop was not built" }
}
$Size = (Get-ChildItem -LiteralPath $Out -Recurse -File | Measure-Object Length -Sum).Sum / 1MB
Write-Host ("Freefall is in {0} ({1:N0} MB). Start it with {2}." -f $Out, $Size, $(if ($Desktop) { "Freefall.exe on the desktop" } else { "Freefall.exe in there" }))
