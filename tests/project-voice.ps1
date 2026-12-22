#requires -Version 5.1
<#
Run from the extracted optional Windows check ZIP with Windows PowerShell 5.1:
  powershell.exe -NoProfile -File .\project-voice.ps1
Uses the owner's existing Codex sign-in and allowance only when run explicitly.
Set COMPANION_CODEX to an absolute native x64 codex.exe path if it is not on PATH.
Synthesizes three fictional requests into private temporary raw PCM files.
No playback, physical input or device enumeration. The one ignored test uses
synthetic transport and a fake T3 peer. Child output is discarded, never logged.
By default only a passing test and validated aggregate counts are printed.
-FixtureReceipt also prints an opaque reference for the fictional test harness.
Temporary files are removed on success, failure and timeout.
#>
[CmdletBinding()]
param([ValidateRange(30, 600)][int]$TimeoutSeconds = 180, [switch]$FixtureReceipt)

Set-StrictMode -Version 2.0
$ErrorActionPreference = 'Stop'

function Assert-NativeExecutable([string]$Path) {
    $reader = [IO.BinaryReader]::new([IO.File]::OpenRead($Path))
    try {
        if ($reader.BaseStream.Length -lt 64 -or $reader.ReadUInt16() -ne 0x5A4D) {
            throw 'Expected a Windows executable.'
        }
        $reader.BaseStream.Position = 0x3C
        $offset = $reader.ReadUInt32()
        if ($offset -gt $reader.BaseStream.Length - 24) { throw 'Invalid PE header.' }
        $reader.BaseStream.Position = $offset
        if ($reader.ReadUInt32() -ne 0x4550 -or $reader.ReadUInt16() -ne 0x8664) {
            throw 'Expected a native x64 executable.'
        }
        $reader.BaseStream.Position = $offset + 22
        $flags = $reader.ReadUInt16()
        if (($flags -band 2) -eq 0 -or ($flags -band 0x2000) -ne 0) {
            throw 'Expected an executable, not a library.'
        }
    } finally { $reader.Dispose() }
}

function Invoke-Check([string]$Arguments, [int]$Seconds) {
    $info = [Diagnostics.ProcessStartInfo]::new()
    $info.FileName = $testExe
    $info.Arguments = $Arguments
    $info.WorkingDirectory = $private
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $info.RedirectStandardOutput = $true
    $info.RedirectStandardError = $true
    $info.EnvironmentVariables['COMPANION_CODEX'] = $codex
    $info.EnvironmentVariables['COMPANION_TEST_SPEECH'] = $private
    $info.EnvironmentVariables['COMPANION_TEST_RECEIPT'] = if ($FixtureReceipt) { '1' } else { '0' }
    # A forced process-tree stop skips Rust's temporary directory destructors.
    $info.EnvironmentVariables['TEMP'] = $private
    $info.EnvironmentVariables['TMP'] = $private
    $process = [Diagnostics.Process]::new()
    $process.StartInfo = $info
    $started = $false
    try {
        $started = $process.Start()
        if (-not $started) { throw 'Could not start the check.' }
        $stdout = $process.StandardOutput.ReadToEndAsync()
        $stderr = $process.StandardError.ReadToEndAsync()
        $elapsed = [Diagnostics.Stopwatch]::StartNew()
        while (-not $process.WaitForExit(200)) {
            if ($elapsed.Elapsed.TotalSeconds -ge $Seconds) { throw 'The check timed out.' }
        }
        if (-not [Threading.Tasks.Task]::WaitAll([Threading.Tasks.Task[]]@($stdout, $stderr), 5000)) {
            throw 'The check output did not close.'
        }
        [PSCustomObject]@{ ExitCode = $process.ExitCode; Output = $stdout.Result }
    } finally {
        try {
            if ($started -and -not $process.HasExited) {
                # Kill descendants too. In PowerShell 5.1, redirected native stderr
                # can otherwise throw before we check whether the process stopped.
                $preference = $ErrorActionPreference
                try {
                    $ErrorActionPreference = 'Continue'
                    & "$env:SystemRoot\System32\taskkill.exe" /PID $process.Id /T /F > $null 2>&1
                } finally { $ErrorActionPreference = $preference }
                if (-not $process.WaitForExit(5000)) { throw 'Could not stop the check.' }
            }
        } finally { $process.Dispose() }
    }
}

$private = $null
$exitCode = 1
$phase = 'checking native executables'
$metrics = @()
try {
    if ($env:OS -ne 'Windows_NT' -or $PSVersionTable.PSEdition -ne 'Desktop') {
        throw 'Run this script in Windows PowerShell 5.1.'
    }
    $testExe = Join-Path $PSScriptRoot 'voice-check.exe'
    Assert-NativeExecutable $testExe
    $codex = $env:COMPANION_CODEX
    if ([string]::IsNullOrWhiteSpace($codex)) {
        $codex = (Get-Command codex.exe -CommandType Application -ErrorAction Stop | Select-Object -First 1).Source
    }
    if ($codex -notmatch '^(?:[A-Za-z]:[\\/]|\\\\[^\\]+\\[^\\]+\\)' -or
        [IO.Path]::GetFileName($codex) -ine 'codex.exe') {
        throw 'COMPANION_CODEX must name an absolute native codex.exe.'
    }
    $codex = (Get-Item -LiteralPath $codex -Force).FullName
    Assert-NativeExecutable $codex

    $phase = 'creating private temporary files'
    $security = [Security.AccessControl.DirectorySecurity]::new()
    $security.SetAccessRuleProtection($true, $false)
    $sid = [Security.Principal.WindowsIdentity]::GetCurrent().User
    $rule = [Security.AccessControl.FileSystemAccessRule]::new(
        $sid, 'FullControl', 'ContainerInherit, ObjectInherit', 'None', 'Allow')
    $security.AddAccessRule($rule)
    $candidate = Join-Path ([Environment]::GetFolderPath("LocalApplicationData")) ('companion-voice-check-' + [Guid]::NewGuid().ToString('N'))
    if (Test-Path -LiteralPath $candidate) { throw 'Expected a fresh directory.' }
    [IO.Directory]::CreateDirectory($candidate, $security) | Out-Null
    $private = $candidate

    $phase = 'listing the exact ignored test'
    $test = 'project_call::tests::fictional_voice'
    $listed = Invoke-Check "--list --ignored --exact $test --format terse --color never" 15
    $names = @($listed.Output -split '\r?\n' | Where-Object { $_ -match ': (test|benchmark)$' })
    if ($listed.ExitCode -ne 0 -or $names.Count -ne 1 -or $names[0] -cne "${test}: test") {
        throw 'The exact ignored test is unavailable.'
    }

    $phase = 'synthesizing fictional speech'
    Add-Type -AssemblyName System.Speech
    $format = [System.Speech.AudioFormat.SpeechAudioFormatInfo]::new(
        48000, [System.Speech.AudioFormat.AudioBitsPerSample]::Sixteen,
        [System.Speech.AudioFormat.AudioChannel]::Mono)
    $phrases = [ordered]@{
        'red.pcm' = 'Where does Red Ferry stand, and what is the evidence?'
        'blue.pcm' = 'Correction. I meant Blue Ferry. Give me the Blue Ferry project update and evidence instead.'
        'ask.pcm' = 'For Blue Ferry, queue a follow up in my assistant inbox. Use exactly these three words, no punctuation. Check the radio.'
    }
    $speaker = [System.Speech.Synthesis.SpeechSynthesizer]::new()
    try {
        $speaker.SetOutputToNull()
        $speaker.Rate = 0
        $speaker.Volume = 100
        $speaker.SelectVoiceByHints([System.Speech.Synthesis.VoiceGender]::NotSet,
            [System.Speech.Synthesis.VoiceAge]::NotSet, 0, [Globalization.CultureInfo]::GetCultureInfo('en-US'))
        foreach ($phrase in $phrases.GetEnumerator()) {
            $stream = [IO.MemoryStream]::new()
            try {
                # This output method writes headerless little-endian PCM.
                $speaker.SetOutputToAudioStream($stream, $format)
                $speaker.Speak($phrase.Value)
                $speaker.SetOutputToNull()
                if ($stream.Length -eq 0 -or $stream.Length % 2 -ne 0 -or $stream.Length -gt 48000 * 2 * 20) {
                    throw 'Synthetic PCM must contain at most 20 seconds of mono 48 kHz i16.'
                }
                $file = [IO.File]::Open((Join-Path $private $phrase.Key), 'CreateNew', 'Write', 'None')
                try { $stream.Position = 0; $stream.CopyTo($file) } finally { $file.Dispose() }
            } finally { $stream.Dispose() }
        }
    } finally { $speaker.Dispose() }

    $phase = 'running the one ignored test'
    $reportPath = Join-Path $private 'result.json'
    if (Test-Path -LiteralPath $reportPath) { throw 'The result must be fresh.' }
    $result = Invoke-Check "--ignored --exact $test --test-threads=1 --format pretty --color never" $TimeoutSeconds
    if ($result.ExitCode -ne 0 -or $result.Output -notmatch '(?m)^test result: ok\. 1 passed; 0 failed; 0 ignored; 0 measured; \d+ filtered out; finished in [^\r\n]+\r?$') {
        throw 'Expected exactly one passing test.'
    }

    $phase = 'validating the fresh aggregate result'
    $file = Get-Item -LiteralPath $reportPath -Force
    if ($file.PSIsContainer -or ($file.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0 -or
        $file.Length -eq 0 -or $file.Length -gt 16384) { throw 'Invalid result file.' }
    $report = [IO.File]::ReadAllText($reportPath) | ConvertFrom-Json
    $fields = @('spoken_requests', 'corrections', 'source_opens', 'approvals', 'dispatches',
        'repeated_prompts', 'copied_ids', 'missing_evidence', 'remote_signal_frames')
    foreach ($name in $fields) {
        $property = $report.PSObject.Properties[$name]
        if ($null -eq $property) { throw 'A required count is missing.' }
        $value = $property.Value
        if (($value -isnot [int] -and $value -isnot [long]) -or $value -lt 0 -or $value -gt [uint32]::MaxValue) {
            throw 'Counts must be UInt32 integers.'
        }
        $metrics += '{0}={1}' -f $name, ([uint32]$value)
    }
    if ($FixtureReceipt) {
        $phase = 'checking the fictional receipt'
        $receipt = $report.fixture_receipt
        if ($null -eq $receipt) {
            $metrics += 'fixture_receipt=unavailable'
        } elseif ($receipt -is [string] -and $receipt -cmatch '\Aferry-v1-[0-3]-[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}\z') {
            $metrics += 'fixture_receipt=' + $receipt
        } else { throw 'Unexpected receipt.' }
    }
    $exitCode = 0
} catch {
    # Exceptions and child output can contain private paths or payloads.
    Write-Output "Voice check failed during $phase. Child output was discarded."
} finally {
    if ($private -and (Test-Path -LiteralPath $private)) {
        try { Remove-Item -LiteralPath $private -Recurse -Force -ErrorAction Stop }
        catch { $exitCode = 1; Write-Output 'Voice check could not remove its temporary files.' }
    }
}
if ($exitCode -eq 0) {
    Write-Output 'Voice check passed: exactly 1 test.'
    $metrics | ForEach-Object { Write-Output $_ }
}
exit $exitCode
