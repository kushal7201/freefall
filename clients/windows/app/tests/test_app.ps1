# Drives Freefall.exe --test through UI Automation against fake_engine.py.
# Its windows stay far off every screen, never take the focus, and nothing of
# the user's is read or changed: settings live in a temp folder, keys,
# clipboard and "open at login" are pretended, there is no tray icon.
#
#   powershell -File clients\windows\app\tests\test_app.ps1 [-Exe FILE] [-Python FILE] [-Only NAME] [-Patience N]
#
# Exit code 0 when everything passed and no process was left behind.
param(
    [string]$Exe = (Join-Path $PSScriptRoot '..\..\packaging\out\app\Freefall.exe'),
    [string]$Python = '',
    [string]$Only = '',
    [double]$Patience = 3 # a busy PC is slow: every wait is this many times as long
)
$ErrorActionPreference = 'Stop'
$Exe = [System.IO.Path]::GetFullPath($Exe)
if (-not (Test-Path $Exe)) { throw "Build it first: $Exe is not there." }
if (-not $Python) { $Python = (Get-Command python).Source }
$fake = Join-Path $PSScriptRoot 'fake_engine.py'
# An earlier run could not delete its folder: it had a library of it loaded.
Get-ChildItem ([System.IO.Path]::GetTempPath()) -Directory -Filter 'freefall-e2e-*' | Remove-Item -Recurse -Force -ErrorAction SilentlyContinue
$work = Join-Path ([System.IO.Path]::GetTempPath()) ('freefall-e2e-' + $PID)
New-Item -ItemType Directory -Force $work | Out-Null

# The COM client of UI Automation, from the type library Windows ships (Uia.cs says why).
Add-Type -TypeDefinition @'
using System;
using System.Reflection;
using System.Reflection.Emit;
using System.Runtime.InteropServices;
public sealed class TypeLibrary : ITypeLibImporterNotifySink {
    [DllImport("oleaut32.dll", CharSet = CharSet.Unicode, PreserveSig = false)]
    static extern void LoadTypeLibEx(string file, int register, [MarshalAs(UnmanagedType.Interface)] out object library);
    public void ReportEvent(ImporterEventKind kind, int code, string message) { }
    public Assembly ResolveRef(object library) { return null; }
    public static void Save(string library, string name, string folder) {
        object lib;
        LoadTypeLibEx(library, 2, out lib);
        string before = Environment.CurrentDirectory;
        Environment.CurrentDirectory = folder; // the converter writes next to us
        try { new TypeLibConverter().ConvertTypeLibToAssembly(lib, name + ".dll", 0, new TypeLibrary(), null, null, name, null).Save(name + ".dll"); }
        finally { Environment.CurrentDirectory = before; }
    }
}
'@
[TypeLibrary]::Save((Join-Path $env:WINDIR 'System32\UIAutomationCore.dll'), 'Interop.Uia', $work)
$interop = Join-Path $work 'Interop.Uia.dll'
[System.Reflection.Assembly]::LoadFrom($interop) | Out-Null
Add-Type -TypeDefinition ([System.IO.File]::ReadAllText((Join-Path $PSScriptRoot 'Uia.cs'))) -ReferencedAssemblies $interop

$script:passed = 0
$script:failed = @()
$script:app = $null
$script:pids = @()
$script:seenInFront = ''
$script:seenOnScreen = $false

# ---- starting and looking ----

function Start-App([string[]]$FakeArguments = @(), [string]$Engine = '', [string]$Folder = '') {
    $script:folder = if ($Folder) { $Folder } else { Join-Path $work ([guid]::NewGuid().ToString('N').Substring(0, 8)) }
    New-Item -ItemType Directory -Force $script:folder | Out-Null
    $script:log = Join-Path $script:folder 'fake.log'
    if (-not $Engine) { $Engine = "`"$Python`" `"$fake`" --log `"$($script:log)`" " + ($FakeArguments -join ' ') }
    $i = New-Object System.Diagnostics.ProcessStartInfo $Exe, '--test'
    $i.UseShellExecute = $false
    $i.EnvironmentVariables['FREEFALL_ENGINE'] = $Engine
    $i.EnvironmentVariables['FREEFALL_APP_DATA'] = $script:folder
    $script:app = [System.Diagnostics.Process]::Start($i)
    $script:pids += $script:app.Id
}

function Use-Settings([hashtable]$Values) {
    # A folder with these settings already in it, as after an earlier run.
    $f = Join-Path $work ([guid]::NewGuid().ToString('N').Substring(0, 8))
    New-Item -ItemType Directory -Force $f | Out-Null
    $all = @{ onboarded = $true; consent = @() } + $Values
    [System.IO.File]::WriteAllText((Join-Path $f 'settings.json'), (ConvertTo-Json $all -Compress))
    return $f
}

function Watch-Screen {
    if ($script:app -and -not $script:app.HasExited) {
        if ([Uia]::OnScreen($script:app.Id) -gt 0) { $script:seenOnScreen = $true }
        if ([Uia]::InFront($script:app.Id)) {
            # Give the user the focus back at once, and say where it happened.
            $script:seenInFront = "$($script:test)"
            $script:app.Kill()
            throw 'the app came to the front'
        }
    }
}

function Wait-For([scriptblock]$What, [string]$Name, [double]$Seconds = 10) {
    $end = [DateTime]::UtcNow.AddSeconds($Seconds * $Patience)
    while ($true) {
        Watch-Screen
        $got = $null
        try { $got = & $What } catch [System.Runtime.InteropServices.COMException] { } # it went away while we looked
        if ($got) { return $got }
        if ([DateTime]::UtcNow -gt $end) { throw "waited $($Seconds * $Patience) s for: $Name" }
        Start-Sleep -Milliseconds 60
    }
}

function Find([string]$Id) { return [Uia]::Find($script:app.Id, $Id) }
function Find-Named([string]$Id, [string]$Like) { return [Uia]::FindNamed($script:app.Id, $Id, $Like) }
function Get-It([string]$Id, [double]$Seconds = 10) { return Wait-For { Find $Id } "the element $Id" $Seconds }
function Text([string]$Id) { $e = Find $Id; if ($e) { return $e.Name } return '' }

function Click([string]$Id, [string]$Like = '') {
    $e = if ($Like) { Wait-For { Find-Named $Id $Like } "the button $Id, $Like" } else { Get-It $Id }
    Wait-For { $e.Enabled } "$Id to be enabled" | Out-Null
    $e.Invoke()
    Watch-Screen
}
function Pick([string]$Id) { (Get-It $Id).Select(); Watch-Screen }
function Toggle([string]$Id) { (Get-It $Id).Toggle(); Watch-Screen }
function Is-On([string]$Id) { return (Get-It $Id).IsOn }
function Write-Into([string]$Id, [string]$Text) { (Get-It $Id).Value = $Text; Watch-Screen }
function Read-From([string]$Id) { return (Get-It $Id).Value }
function Document([string]$Id) { return (Get-It $Id).Text }
function Choose([string]$Picker, [string]$Like) {
    (Get-It $Picker).Expand()
    (Wait-For { [Uia]::Item($script:app.Id, "$Picker-list", $Like) } "$Like in the list of $Picker").Select()
    Watch-Screen
}

function Log-Lines {
    if (-not (Test-Path $script:log)) { return @() }
    $s = New-Object System.IO.FileStream $script:log, 'Open', 'Read', 'ReadWrite'
    $r = New-Object System.IO.StreamReader $s, ([System.Text.Encoding]::UTF8)
    $text = $r.ReadToEnd()
    $r.Dispose()
    return @($text -split "`n" | Where-Object { $_.Trim() })
}
function Sent([string]$Verb = '') {
    # What the app sent so far, oldest first.
    $all = @(Log-Lines | ForEach-Object { ConvertFrom-Json $_ })
    if ($Verb) { return @($all | Where-Object { $_.do -eq $Verb }) }
    return $all
}
function Last([string]$Verb) { $all = @(Sent $Verb); if ($all.Count) { return $all[-1] } return $null }
function Ask([string]$Text) { Write-Into 'panel-ask' $Text; Click 'panel-send' }
function Check-That([string]$What, $Ok) { if (-not $Ok) { throw "not true: $What" } }
function Wait-Ready { Wait-For { (Text 'panel-status') -eq 'Ready' } 'the panel to be ready' 20 | Out-Null }
function Saved { return ConvertFrom-Json ([System.IO.File]::ReadAllText((Join-Path $script:folder 'settings.json'))) }
function Engine-Pids { return @(Sent | Where-Object { $_.start } | ForEach-Object { [int]$_.start }) }
function Gone([int]$Id) { return $null -eq (Get-Process -Id $Id -ErrorAction SilentlyContinue) }

function Stop-App {
    if (-not $script:app -or $script:app.HasExited) { return }
    Click 'panel-quit'
    if (-not $script:app.WaitForExit(8000)) { throw 'the app did not quit in 8 s' }
}

function Test([string]$Name, [scriptblock]$Body) {
    if ($Only -and $Name -notlike "*$Only*") { return }
    $clock = [System.Diagnostics.Stopwatch]::StartNew()
    $script:test = $Name
    try {
        & $Body
        $log = Join-Path $script:folder 'logs\app.log'
        if (Test-Path $log) { if (Select-String -Path $log -SimpleMatch 'a window was activated' -Quiet) { throw 'a window was activated' } }
        $script:passed++
        Write-Host ("ok    {0} ({1:0.0} s)" -f $Name, $clock.Elapsed.TotalSeconds)
    }
    catch {
        $script:failed += $Name
        Write-Host ("FAIL  {0}: {1}" -f $Name, $_.Exception.Message) -ForegroundColor Red
        Write-Host ("      {0}" -f ($_.ScriptStackTrace -split "`n")[0])
        $appLog = Join-Path $script:folder 'logs\app.log'
        if (Test-Path $appLog) { Get-Content $appLog -Tail 5 | ForEach-Object { Write-Host "      app.log: $_" } }
    }
    finally {
        if ($script:app -and -not $script:app.HasExited) { $script:app.Kill(); $script:app.WaitForExit(5000) | Out-Null }
        foreach ($id in Engine-Pids) {
            $end = [DateTime]::UtcNow.AddSeconds(5)
            while (-not (Gone $id) -and [DateTime]::UtcNow -lt $end) { Start-Sleep -Milliseconds 100 }
            if (-not (Gone $id)) { $script:failed += "$Name left an engine running"; Stop-Process -Id $id -Force -ErrorAction SilentlyContinue }
        }
        $script:app = $null
    }
}

# ---- the tests ----

Test 'rules: --check' {
    $script:folder = $work
    $script:log = Join-Path $work 'none.log'
    $out = Join-Path $work 'check.txt'
    $p = Start-Process $Exe -ArgumentList '--check', "`"$out`"" -PassThru -WindowStyle Hidden
    $handle = $p.Handle # keeps the exit code readable
    if (-not $p.WaitForExit(120000)) { $p.Kill(); throw 'it did not end' }
    $bad = @(Get-Content $out | Where-Object { $_ -like 'FAIL*' })
    Write-Host "      $((Get-Content $out)[-1])"
    Check-That ("every rule holds: " + ($bad -join '; ')) ($p.ExitCode -eq 0)
}

Test 'settings match APP.md' {
    # The table of APP.md and the first line the app sends have the same keys and defaults.
    Start-App
    Wait-For { @(Sent 'configure').Count -gt 0 } 'the first configure' | Out-Null
    Check-That 'configure is the first line' (@(Sent | Where-Object { $_.do })[0].do -eq 'configure')
    $sent = @(Sent 'configure')[0].settings
    $doc = Get-Content (Join-Path $PSScriptRoot '..\..\APP.md') -Raw
    $table = ($doc -split '### Settings')[1]
    $table = ($table -split '## Engine to app')[0]
    $n = 0
    foreach ($m in [regex]::Matches($table, '(?m)^\| `(\w+)` \| `([^`]*)` \|')) {
        $key = $m.Groups[1].Value
        $want = $m.Groups[2].Value.Trim('"')
        Check-That "$key is sent" ($sent.PSObject.Properties.Name -contains $key)
        $value = $sent.$key
        $got = if ($null -eq $value) { 'null' } elseif ($value -is [bool]) { "$value".ToLower() } else { "$value" }
        Check-That "$key is $want by default, not $got" ($got -eq $want)
        $n++
    }
    Check-That 'the table was read' ($n -ge 20)
    Check-That "nothing else is sent" (@($sent.PSObject.Properties).Count -eq $n)
}

Test 'first run: the five pages' {
    Start-App -FakeArguments '--no-speech'
    Get-It 'window-welcome-to-freefall' 20 | Out-Null
    Check-That 'no panel yet' ($null -eq (Find 'panel-ask'))
    Click 'welcome-look'
    Wait-For { (Text 'welcome-result') -like '*dry run*' } 'what the first look did' | Out-Null
    Check-That 'asked as a dry run' ((Last 'ask').text -eq 'scroll down' -and (Last 'ask').replay -eq $true)
    Check-That 'nothing was connected before a yes' (@(Sent 'connect').Count -eq 0)
    Click 'welcome-next'
    Wait-For { (Text 'welcome-title') -eq 'A model on this PC' } 'the model page' | Out-Null
    Click 'welcome-next'
    Wait-For { (Text 'welcome-title') -like 'What stays*' } 'the privacy page' | Out-Null
    Check-That 'no Skip here' ($null -eq (Find 'welcome-skip'))
    Check-That 'the words are there' ((Text 'welcome-disclosure') -like '*on this PC only*')
    Pick 'welcome-capture-app'
    Wait-For { -not (Find 'welcome-next').Enabled } 'an app to be needed first' | Out-Null
    Choose 'welcome-private-app' 'Google Chrome*'
    Wait-For { (Find 'welcome-next').Enabled } 'the yes to be possible' | Out-Null
    Pick 'welcome-capture-screen'
    Check-That 'no yes yet' (@(Sent 'consent').Count -eq 0)
    Click 'welcome-next'
    Wait-For { (Text 'welcome-title') -eq 'Talk to it' } 'the voice page' | Out-Null
    Check-That 'one yes, to nobody outside' (@(Sent 'consent').Count -eq 1 -and @((Last 'consent').accept).Count -eq 0)
    Check-That 'written down at once' ($null -ne (Saved).consent)
    Wait-For { (Saved).welcome_step -eq 3 } 'the page to be remembered' | Out-Null
    Click 'speech-download' 'Download Whisper Small*'
    Wait-For { (Last 'configure').settings.stt -eq 'whisper:small' } 'the downloaded speech model to be used' | Out-Null
    Click 'welcome-mic-test'
    Wait-For { (Text 'welcome-mic-result') -eq 'I can hear you.' } 'the microphone to be heard' | Out-Null
    Click 'welcome-mic-test'
    Wait-For { (Text 'welcome-mic-result') -eq 'Your microphone works.' } 'the result of the test' | Out-Null
    Check-That 'the test ends with stop, so nothing said is asked' ((Last 'stop') -and @(Sent 'talk' | Where-Object { -not $_.on }).Count -eq 0)
    Click 'welcome-skip'
    Click 'welcome-try'
    Wait-For { (Text 'welcome-result') -like 'Done*' } 'the real try' | Out-Null
    Check-That 'asked for real' ((Last 'ask').text -eq 'open Notepad' -and (Last 'ask').replay -eq $false)
    Toggle 'welcome-memory'
    Click 'welcome-next'
    Wait-Ready
    Check-That 'the pages are gone' ($null -eq (Find 'window-welcome-to-freefall'))
    Check-That 'remembered' ((Saved).onboarded -eq $true -and (Saved).memory -eq $false)
    Stop-App
}

Test 'first run: closed and resumed' {
    Start-App
    Click 'welcome-next'
    Wait-For { (Text 'welcome-title') -eq 'A model on this PC' } 'the model page' 20 | Out-Null
    $f = $script:folder
    $script:app.Kill()
    $script:app.WaitForExit()
    Start-App -Folder $f
    Wait-For { (Text 'welcome-title') -eq 'A model on this PC' } 'the same page again' 20 | Out-Null
}

Test 'ask: text, steps, recent, words of every language' {
    Start-App -Folder (Use-Settings @{})
    Wait-Ready
    Check-That 'connected at the start' (@(Sent 'connect').Count -eq 1)
    $words = 'search "caf' + [char]0xE9 + '" ' + [char]0x939 + [char]0x93F + [char]0x902 + ' ' + [char]::ConvertFromUtf32(0x1F680) + ' \ </a>'
    Ask $words
    Wait-For { (Text 'panel-task') -eq $words } 'the task' | Out-Null
    Check-That 'the text arrives as it was typed' ((Last 'ask').text -ceq $words)
    Wait-For { Find-Named 'step' 'Clicked the search field, done*' } 'the second step' | Out-Null
    Wait-For { Find-Named 'recent' 'search*done*' } 'the task under Recent' | Out-Null
    Check-That 'the field is empty again' ((Read-From 'panel-ask') -eq '')
    Check-That 'one request' (@(Sent 'ask').Count -eq 1)
    Click 'recent' 'search*'
    Check-That 'Recent fills the field' ((Read-From 'panel-ask') -ceq $words)
    Stop-App
    Check-That 'quit was said' (@(Sent 'quit').Count -eq 1 -and @(Sent | Where-Object { $_.end }).Count -eq 1)
}

Test 'confirm: one answer, yes, no and silence' {
    Start-App -Folder (Use-Settings @{ countdown = 3 })
    Wait-Ready
    Ask 'send the mail'
    Wait-For { (Text 'confirm-text') -eq 'Send the mail?' } 'the question' | Out-Null
    Click 'confirm-allow'
    Wait-For { $null -eq (Find 'confirm-card') -and $null -eq (Find 'confirm-allow') } 'the question to go away' | Out-Null
    Wait-For { (Text 'panel-status') -eq 'Ready' } 'the end' | Out-Null
    $c = @(Sent 'confirm')
    Check-That 'one yes' ($c.Count -eq 1 -and $c[0].approved -eq $true -and $c[0].id)
    Ask 'delete the file'
    Click 'confirm-cancel'
    Wait-For { Find-Named 'recent' 'delete the file, did not finish*' } 'it not to be done' | Out-Null
    Check-That 'one no' (@(Sent 'confirm').Count -eq 2 -and (Last 'confirm').approved -eq $false)
    Ask 'send another'
    Get-It 'confirm-allow' | Out-Null
    Wait-For { $null -eq (Find 'confirm-allow') } 'the question to end by itself' 8 | Out-Null
    Check-That 'silence sends nothing' (@(Sent 'confirm').Count -eq 2)
    Stop-App
}

Test 'stop and the status' {
    Start-App -Folder (Use-Settings @{})
    Wait-Ready
    Ask 'slow'
    Wait-For { Find-Named 'step' 'Looking at the window, working*' } 'the step' | Out-Null
    Click 'panel-stop'
    Wait-For { (Text 'panel-status') -eq 'Stopped' } 'the word Stopped' | Out-Null
    Wait-For { $null -eq (Find 'panel-stop') } 'the task to go away' | Out-Null
    Wait-Ready
    Check-That 'stop was sent once' (@(Sent 'stop').Count -eq 1)
    Stop-App
}

Test 'mode: sent, saved, Drive needs permission' {
    Start-App -Folder (Use-Settings @{})
    Wait-Ready
    Check-That 'Drive is off' (-not (Get-It 'mode-drive').Enabled)
    Pick 'mode-guide'
    Wait-For { (Last 'configure').settings.mode -eq 'guide' } 'configure with the mode' | Out-Null
    Check-That 'the note follows' ((Text 'panel-mode-note') -like 'Explains*')
    Click 'panel-settings'
    Pick 'settings-safety'
    Toggle 'set-drive_allowed'
    Wait-For { (Find 'mode-drive').Enabled } 'Drive to be possible' | Out-Null
    Pick 'mode-drive'
    Wait-For { (Last 'configure').settings.mode -eq 'drive' -and (Last 'configure').settings.drive_allowed } 'Drive' | Out-Null
    Toggle 'set-drive_allowed'
    Wait-For { (Last 'configure').settings.mode -eq 'background' } 'Background again without the permission' | Out-Null
    Stop-App
}

Test 'answers: read, copy, insert, problems' {
    Start-App -Folder (Use-Settings @{})
    Wait-Ready
    Ask 'what can you do?'
    Wait-For { Find 'answer-text' } 'the answer' | Out-Null
    $t = Document 'answer-text'
    Check-That 'shown without marks' ($t -like '*You can ask for things*' -and $t -like '*open apps*' -and $t -notlike '*`**')
    Click 'answer-copy'
    Wait-For { (Text 'answer-copy') -eq 'Copied' } 'Copied' | Out-Null
    Click 'answer-insert'
    Wait-For { @(Sent 'insert').Count -eq 1 } 'insert' | Out-Null
    Check-That 'the whole answer, with its marks' ((Last 'insert').text -like 'You can `*`*ask`*`* for things*')
    Check-That 'the panel made room' ($null -eq (Find 'panel-ask'))
}

Test 'answers: read aloud when the user asks, with spoken replies off' {
    Start-App -Folder (Use-Settings @{})
    Wait-Ready
    Ask 'what can you do?'
    Wait-For { Find 'answer-text' } 'an answer' | Out-Null
    Check-That 'not read' (@(Sent 'speaking').Count -eq 0)
    Ask 'read this to me'
    Wait-For { (Document 'answer-text') -like '*Milk, eggs*' } 'the text' | Out-Null
    Wait-For { @(Sent 'speaking' | Where-Object { $_.on }).Count -eq 1 } 'the voice' | Out-Null
    Wait-For { -not (Last 'speaking').on } 'its end' | Out-Null
}

Test 'answers: a problem is never inserted' {
    Start-App -Folder (Use-Settings @{})
    Wait-Ready
    Ask 'fail'
    Wait-For { (Document 'answer-text') -like '*took too long*' } 'the problem' | Out-Null
    Check-That 'no Insert' ($null -eq (Find 'answer-insert'))
    Click 'answer-report'
    Wait-For { (Text 'answer-report') -eq 'Copied' } 'the report' | Out-Null
    Check-That 'the engine was asked' (@(Sent 'report').Count -eq 1)
    Click 'answer-dismiss'
    Wait-For { $null -eq (Find 'answer-text') } 'the card to go' | Out-Null
    Ask 'notice'
    Wait-For { (Text 'model-text') -or (Text 'notice-text') } 'the notice' | Out-Null
    Stop-App
}

Test 'work in one app' {
    Start-App -Folder (Use-Settings @{})
    Wait-Ready
    Wait-For { (Read-From 'panel-target') -eq 'Notepad' } 'the app in front' | Out-Null
    Choose 'panel-target' 'Google Chrome*'
    Wait-For { (Last 'target').pid -eq 4343 } 'target' | Out-Null
    $line = Log-Lines | Where-Object { $_ -like '*"target"*' } | Select-Object -Last 1
    Check-That 'the start time is exact' ($line -match '133000000000000002')
    Wait-For { (Read-From 'panel-target') -eq 'Google Chrome' } 'the name' | Out-Null
    Choose 'panel-target' 'The app you are in*'
    Wait-For { (Last 'target').pid -eq 0 -and (Last 'target').started -eq 0 } 'unpinned' | Out-Null
    Stop-App
}

Test 'voice: button, hands-free, a timer' {
    Start-App -Folder (Use-Settings @{ speak_replies = $true })
    Wait-Ready
    Click 'panel-mic'
    Wait-For { (Text 'panel-status') -eq 'Listening' } 'listening' | Out-Null
    Check-That 'the button says how to stop' ((Text 'panel-mic') -eq 'Stop listening')
    Click 'panel-mic'
    Wait-For { @(Sent 'talk').Count -eq 2 -and -not (Last 'talk').on } 'the end of talking' | Out-Null
    Wait-For { Find-Named 'recent' 'scroll down*' } 'what was heard' | Out-Null
    Toggle 'panel-live'
    Wait-For { (Last 'live').on -eq $true -and (Is-On 'panel-live') } 'hands-free' | Out-Null
    Toggle 'panel-live'
    Wait-For { (Last 'live').on -eq $false -and -not (Is-On 'panel-live') } 'hands-free off' | Out-Null
    Ask 'what now'
    Wait-For { @(Sent 'speaking' | Where-Object { $_.on }).Count -ge 1 } 'the reply to be read out' 15 | Out-Null
    Wait-For { @(Sent 'speaking' | Where-Object { -not $_.on }).Count -ge 1 } 'the end of reading' 20 | Out-Null
    Ask 'timer'
    Wait-For { (Text 'toast-title') -like 'Time is up. tea, 5 minutes' } 'the timer card' | Out-Null
    Click 'toast-again'
    Wait-For { (Last 'ask').text -eq 'set a timer for 5 minutes' } 'five more minutes' | Out-Null
    Stop-App
}

Test 'settings: models, speech, keys never leave' {
    Start-App -FakeArguments '--no-model' -Folder (Use-Settings @{ stt = 'whisper:small' })
    Wait-Ready
    Wait-For { Find 'model-download' } 'the offer of a model' | Out-Null
    Click 'model-download'
    Wait-For { (Last 'pull').name } 'the download' | Out-Null
    Wait-For { Find 'model-progress' } 'its progress' | Out-Null
    Wait-For { $null -eq (Find 'model-progress') -and $null -eq (Find 'model-download') } 'the card to go when it is there' | Out-Null
    Click 'panel-open-settings'
    Pick 'settings-model'
    Write-Into 'set-pull-name' 'broken-model'
    Click 'set-pull'
    Wait-For { (Last 'pull').name -eq 'broken-model' } 'the second download' | Out-Null
    Click 'use-model' 'Use LiquidAI*'
    Wait-For { (Last 'configure').settings.provider -like 'ollama:LiquidAI/lfm2.5-1.2b*' } 'the picked model' | Out-Null
    (Get-It 'set-hosted').Expand()
    Check-That 'no hosted model without a key' (-not (Get-It 'set-hosted-use').Enabled)
    Choose 'set-hosted-provider' 'OpenAI'
    Write-Into 'set-key' 'sk-secret-do-not-leak-42'
    Click 'set-key-save'
    Wait-For { @(Sent 'keys_changed').Count -eq 1 } 'keys_changed' | Out-Null
    Click 'set-hosted-use'
    Wait-For { (Last 'configure').settings.provider -like 'openai:*' } 'the hosted model' | Out-Null
    Click 'set-key-delete'
    Click 'set-key-delete-yes'
    Wait-For { (Last 'configure').settings.provider -eq '' } 'back to this PC without the key' | Out-Null
    Pick 'settings-voice'
    Click 'speech-download' 'Download Parakeet*'
    Wait-For { (Last 'configure').settings.stt -eq 'parakeet:v3' } 'the new speech model in use' | Out-Null
    Click 'speech-remove' 'Remove Parakeet*'
    Wait-For { (Last 'configure').settings.stt -eq '' } 'automatic again' | Out-Null
    Choose 'set-microphone' 'Headset*'
    Wait-For { (Last 'configure').settings.microphone -eq 'mic-2' } 'the microphone' | Out-Null
    Stop-App
    foreach ($f in Get-ChildItem $script:folder -Recurse -File) {
        Check-That "no key in $($f.Name)" (-not ([System.IO.File]::ReadAllText($f.FullName)).Contains('do-not-leak'))
    }
}

Test 'settings: privacy, memory, notes, shortcuts' {
    Start-App -Folder (Use-Settings @{})
    Wait-Ready
    Click 'panel-settings'
    Pick 'settings-privacy'
    Pick 'set-capture-app'
    Choose 'set-private-app' 'Google Chrome*'
    Wait-For { (Last 'configure').settings.capture -eq 'app' -and (Last 'configure').settings.private_app -eq 'chrome' } 'Private mode' | Out-Null
    Wait-For { (Text 'set-who') -like 'Private: only Google Chrome*stays on this PC.' } 'the words' | Out-Null
    Click 'set-memory-clear'
    Check-That 'asks first' (@(Sent 'clear').Count -eq 0)
    Click 'set-memory-clear-yes'
    Wait-For { (Last 'clear').what -eq 'memory' } 'the memory to be cleared' | Out-Null
    Choose 'set-note-app' 'Notepad*'
    Write-Into 'set-note-text' 'Write in short lines'
    Click 'set-note-add'
    Wait-For { (Last 'note').app -eq 'Notepad' -and (Last 'note').text -eq 'Write in short lines' } 'the note' | Out-Null
    Pick 'settings-shortcuts'
    Click 'key-open-change'
    Wait-For { (Last 'configure').settings.talk_key -eq '' -and (Last 'configure').settings.open_key -eq '' } 'the keys to rest while one is recorded' | Out-Null
    Click 'key-open-change'
    Wait-For { (Last 'configure').settings.talk_key -eq 'ctrl+win' } 'the keys again' | Out-Null
    Click 'key-open-remove'
    Wait-For { (Last 'configure').settings.open_key -eq '' -and (Last 'configure').settings.talk_key -eq 'ctrl+win' } 'no open key' | Out-Null
    Pick 'settings-about'
    Click 'about-update'
    Wait-For { (Text 'about-update-answer') -like 'Freefall 999.0.0 is out*' } 'the answer about updates' | Out-Null
    Pick 'settings-general'
    Toggle 'set-login'
    Check-That 'open at login (pretended)' (Is-On 'set-login')
    Stop-App
}

Test 'history: search, run again, replay, clear' {
    Start-App -Folder (Use-Settings @{})
    Wait-Ready
    Ask 'search one'
    Wait-For { Find-Named 'recent' 'search one*' } 'the first task' | Out-Null
    Ask 'what two'
    Wait-For { Find-Named 'recent' 'what two*' } 'the second task' | Out-Null
    Click 'panel-history'
    Wait-For { (Text 'history-title') -eq 'what two' } 'the newest task' | Out-Null
    Write-Into 'history-search' 'one'
    Wait-For { (Text 'history-title') -eq 'search one' } 'the found task' | Out-Null
    Wait-For { Find-Named 'history-step' 'Pressed Search, done' } 'its steps' | Out-Null
    Click 'history-replay'
    Wait-For { (Last 'ask').text -eq 'search one' -and (Last 'ask').replay -eq $true } 'a dry run' | Out-Null
    Wait-For { @(Sent 'ask').Count -eq 3 } 'three requests' | Out-Null
    Write-Into 'history-search' 'zzz'
    Wait-For { $null -eq (Find 'history-title') } 'nothing to be found' | Out-Null
    Click 'history-clear'
    Click 'history-clear-yes'
    Wait-For { (Last 'clear').what -eq 'history' } 'the history to be cleared' | Out-Null
    Click 'window-close' 'Close'
    Stop-App
}

Test 'what can I say' {
    Start-App -Folder (Use-Settings @{})
    Wait-Ready
    Click 'panel-help'
    Write-Into 'help-search' 'volume 30'
    Wait-For { Find-Named 'example' 'set the volume to 30' } 'the example' | Out-Null
    Click 'example' 'set the volume to 30'
    Wait-For { (Read-From 'panel-ask') -eq 'set the volume to 30' } 'the field to be filled' | Out-Null
    Check-That 'nothing was sent yet' (@(Sent 'ask').Count -eq 0)
    Stop-App
}

Test 'consent: asked when someone new gets data' {
    Start-App -Folder (Use-Settings @{})
    Wait-Ready
    Ask 'share'
    Wait-For { (Text 'consent-text') -like '*OpenRouter (Google model)*' } 'the question who gets data' | Out-Null
    Click 'consent-accept'
    Wait-For { @((Last 'consent').accept) -contains 'OpenRouter (Google model)' } 'the yes' | Out-Null
    Wait-For { @((Saved).consent) -contains 'OpenRouter (Google model)' } 'the yes to be saved' | Out-Null
    Wait-For { $null -eq (Find 'consent-accept') } 'the card to go' | Out-Null
    Stop-App
}

Test 'settings survive a restart' {
    Start-App -Folder (Use-Settings @{})
    Wait-Ready
    Pick 'mode-dry-run'
    Click 'panel-settings'
    Pick 'settings-safety'
    (Get-It 'set-countdown').Number = 42
    Wait-For { (Last 'configure').settings.countdown -eq 42 } 'the countdown' | Out-Null
    $f = $script:folder
    Stop-App
    Start-App -Folder $f
    Wait-Ready
    $first = @(Sent 'configure' | Where-Object { $_.settings.countdown -eq 42 -and $_.settings.mode -eq 'dry-run' })
    Check-That 'the next start sends them first' ($first.Count -ge 2)
    Check-That 'and shows them' ((Text 'panel-mode-note') -like 'Shows what it would do*')
    Stop-App
}

Test 'the engine dies and comes back' {
    Start-App -Folder (Use-Settings @{ mode = 'guide' })
    Wait-Ready
    Ask 'crash'
    Wait-For { @(Engine-Pids).Count -eq 2 } 'a new engine' 15 | Out-Null
    Wait-Ready
    $lines = @(Sent)
    $second = ($lines | ForEach-Object { if ($_.start) { 'start' } else { $_.do } }) -join ' '
    Check-That "settings first, then connect: $second" ($second -match 'start configure connect .*start configure connect')
    Check-That 'the same settings' ((Last 'configure').settings.mode -eq 'guide')
    Ask 'open something'
    Wait-For { Find-Named 'recent' 'open something, done*' } 'work to go on' | Out-Null
    Stop-App
}

Test 'nonsense and floods are survived' {
    Start-App -Folder (Use-Settings @{})
    Wait-Ready
    Ask 'garbage'
    Wait-For { (Document 'answer-text') -like '*Still here*' } 'the answer after the nonsense' | Out-Null
    Ask 'flood'
    Wait-For { (Document 'answer-text') -like '*After the flood*' } 'the answer after the flood' 20 | Out-Null
    Check-That 'the same process' (-not $script:app.HasExited -and @(Engine-Pids).Count -eq 1)
    $errors = @(Get-Content (Join-Path $script:folder 'logs\app.log') | Where-Object { $_ -like '*error in*' })
    Check-That "no errors in app.log: $($errors -join '; ')" ($errors.Count -eq 0)
    Stop-App
}

Test 'a hanging engine does not outlive the app' {
    Start-App -Folder (Use-Settings @{})
    Wait-Ready
    Ask 'hang'
    Start-Sleep -Milliseconds 300
    $id = @(Engine-Pids)[0]
    $clock = [System.Diagnostics.Stopwatch]::StartNew()
    Stop-App
    Check-That "gone after $($clock.Elapsed.TotalSeconds) s" ((Gone $id) -and $clock.Elapsed.TotalSeconds -lt 7)
}

Test 'an app that is killed takes its engine along' {
    Start-App -Folder (Use-Settings @{})
    Wait-Ready
    Ask 'hang'
    Start-Sleep -Milliseconds 300
    $id = @(Engine-Pids)[0]
    $script:app.Kill()
    $script:app.WaitForExit()
    Wait-For { Gone $id } 'the engine to end with it' 3 | Out-Null
}

Test 'damaged settings' {
    $f = Use-Settings @{}
    [System.IO.File]::WriteAllText((Join-Path $f 'settings.json'), '{"mode": "guide", "onboar')
    Start-App -Folder $f
    Get-It 'window-welcome-to-freefall' 20 | Out-Null
    Check-That 'the old file is kept' (([System.IO.File]::ReadAllText((Join-Path $f 'settings.json.bad'))) -like '*onboar')
    Click 'welcome-next'
    Wait-For { Test-Path (Join-Path $f 'settings.json') } 'a new file' | Out-Null
    Check-That 'with the defaults' ((Saved).mode -eq 'background')
}

Test 'no engine' {
    Start-App -Engine '"C:\nowhere\freefall-windows.exe" engine' -Folder (Use-Settings @{})
    Wait-For { (Text 'trouble-text') -like '*engine is missing*' } 'the problem in words' 20 | Out-Null
    Check-That 'the status says so' ((Text 'panel-status') -eq 'Not running')
    Click 'trouble-retry'
    Wait-For { (Text 'trouble-text') -like '*engine is missing*' } 'the same answer' | Out-Null
    Ask 'open Notepad'
    Click 'trouble-report'
    Wait-For { (Text 'trouble-report') -eq 'Copied' } 'a report without the engine' | Out-Null
    Stop-App
}

Test 'idle: no work, little memory, out of captures' {
    Start-App -Folder (Use-Settings @{})
    Wait-Ready
    Ask 'what is this'
    Wait-For { Find 'answer-text' } 'an answer' | Out-Null
    Start-Sleep -Seconds 6 # "done" goes back to idle after 4
    $script:app.Refresh()
    $before = $script:app.TotalProcessorTime.TotalMilliseconds
    Start-Sleep -Seconds 5
    $script:app.Refresh()
    $used = $script:app.TotalProcessorTime.TotalMilliseconds - $before
    $memory = [int]($script:app.PrivateMemorySize64 / 1MB)
    Write-Host "      $used ms of processor time in 5 s, $memory MB private, $([int]($script:app.WorkingSet64 / 1MB)) MB working set"
    Check-That "idle: $used ms in 5 s" ($used -le 60)
    Check-That "memory: $memory MB" ($memory -lt 180)
    if ([Environment]::OSVersion.Version.Build -ge 19041) {
        $seen = [Uia]::Affinities($script:app.Id)
        Check-That "every window is out of captures: $seen" (($seen -split ',' | Where-Object { $_ -ne '17' }).Count -eq 0)
    }
    Stop-App
}

# ---- the end ----

Test 'nothing was on a screen or in front' {
    $script:folder = $work
    $script:log = Join-Path $work 'none.log'
    Check-That 'no window on a monitor' (-not $script:seenOnScreen)
    Check-That "the focus stayed where it was, $($script:seenInFront)" (-not $script:seenInFront)
    foreach ($id in $script:pids) { Check-That "process $id ended" (Gone $id) }
}

Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue
Write-Host ''
Write-Host "$($script:passed) passed, $($script:failed.Count) failed"
if ($script:failed.Count) { $script:failed | ForEach-Object { Write-Host "  $_" }; exit 1 }
exit 0
