#requires -Version 5.1
<#
.SYNOPSIS
    One-shot baseline verification for the httpProxy workspace (WP-00).

.DESCRIPTION
    Runs from the repository root (D:\proxy\new) through scripts/cargo.ps1:
        1. cargo check --workspace
        2. cargo test  --workspace
        3. Regression for t6 F-01: in-process calls of scripts/cargo.ps1 with merged
           stderr must not raise NativeCommandError and must leave $LASTEXITCODE = 0:
               & .\scripts\cargo.ps1 --version 2>&1 | Select-Object -Last 1
               & .\scripts\cargo.ps1 check --workspace 2>&1 | Select-Object -Last 2
        4. Regression for t6 F-02: a child Windows PowerShell session runs verify.ps1
           in-process with merged stderr exactly as documented:
               & .\scripts\verify.ps1 2>&1 | Select-Object -Last 3
           and must observe $LASTEXITCODE = 0. The child is started with
           HTTPX_VERIFY_SKIP_REGRESSION=1 so it runs only steps 1-2 (no recursion).

    Later work packages extend the $steps list / append steps and must keep this
    script passing. Exit code is 0 only when every step succeeds; otherwise the
    non-zero exit code of the first failing cargo invocation is returned (1 when a
    regression check itself fails or throws).

    Windows PowerShell 5.1: cargo writes progress to stderr. Child scripts and native
    commands are invoked inside a local $ErrorActionPreference = 'Continue' scope
    (restored in finally) so stderr may pass through or be merged by the caller; the
    pass/fail decision is still made exclusively from $LASTEXITCODE.
#>
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$scriptDir = $PSScriptRoot
$workspaceRoot = Split-Path -Parent $scriptDir
$cargoWrapper = Join-Path $scriptDir 'cargo.ps1'

Set-Location -LiteralPath $workspaceRoot

# ---------------------------------------------------------------------------
# Steps 1-2: baseline cargo check + test (run through the toolchain wrapper).
# ---------------------------------------------------------------------------
$steps = @(
    [pscustomobject]@{ Name = 'cargo fmt --all -- --check'; Arguments = @('fmt', '--all', '--', '--check') },
    [pscustomobject]@{ Name = 'cargo clippy --workspace --all-targets -- -D warnings'; Arguments = @('clippy', '--workspace', '--all-targets', '--', '-D', 'warnings') },
    [pscustomobject]@{ Name = 'cargo check --workspace'; Arguments = @('check', '--workspace') },
    [pscustomobject]@{ Name = 'cargo test --workspace'; Arguments = @('test', '--workspace') }
)

foreach ($step in $steps) {
    Write-Host ('[verify] ==> ' + $step.Name)
    $cargoArguments = $step.Arguments
    # Why: in-process stderr from cargo must not become a NativeCommandError under
    # 'Stop' (PS 5.1). Only $LASTEXITCODE decides whether this step failed.
    $previousErrorActionPreference = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        & $cargoWrapper @cargoArguments
        $exitCode = $LASTEXITCODE
    }
    finally {
        $ErrorActionPreference = $previousErrorActionPreference
    }
    if ($exitCode -ne 0) {
        [Console]::Error.WriteLine('[verify] FAILED (exit code ' + $exitCode + '): ' + $step.Name)
        exit $exitCode
    }
}

# ---------------------------------------------------------------------------
# Steps 3-4: in-process merged-stderr regressions (t6 F-01 / F-02). They are
# skipped in the nested child session started by step 4 (recursion guard).
# ---------------------------------------------------------------------------
if ($env:HTTPX_VERIFY_SKIP_REGRESSION -eq '1') {
    Write-Host ('[verify] OK: all ' + $steps.Count + ' baseline checks passed.')
    exit 0
}

Write-Host '[verify] ==> regression F-01: scripts/cargo.ps1 in-process with merged stderr'
$inProcessChecks = @(
    [pscustomobject]@{ Label = 'cargo.ps1 --version 2>&1 | Select-Object -Last 1'; Arguments = @('--version'); Tail = 1; Expected = '^cargo \d+\.\d+\.\d+' },
    [pscustomobject]@{ Label = 'cargo.ps1 check --workspace 2>&1 | Select-Object -Last 2'; Arguments = @('check', '--workspace'); Tail = 2; Expected = 'Finished' }
)
foreach ($check in $inProcessChecks) {
    $cargoArguments = $check.Arguments
    $tailLines = @()
    $checkExitCode = 1
    $checkError = ''
    $previousErrorActionPreference = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        $tailLines = @(& $cargoWrapper @cargoArguments 2>&1 | Select-Object -Last $check.Tail)
        $checkExitCode = $LASTEXITCODE
    }
    catch {
        $checkError = $_.Exception.Message
    }
    finally {
        $ErrorActionPreference = $previousErrorActionPreference
    }
    $tailText = (@($tailLines | ForEach-Object { $_.ToString() }) -join "`n").Trim()
    Write-Host ('[verify]   ' + $check.Label + ' -> exit ' + $checkExitCode)
    Write-Host ('[verify]   tail: ' + (($tailText -split "`r?`n" | Where-Object { $_ -ne '' }) -join ' / '))
    if ($checkExitCode -ne 0 -or $tailText -notmatch $check.Expected) {
        if ($checkError -ne '') { [Console]::Error.WriteLine('[verify] regression error: ' + $checkError) }
        [Console]::Error.WriteLine('[verify] FAILED: regression F-01 (' + $check.Label + '), exit=' + $checkExitCode)
        if ($checkExitCode -eq 0) { exit 1 }
        exit $checkExitCode
    }
}

Write-Host '[verify] ==> regression F-02: & .\scripts\verify.ps1 2>&1 | Select-Object -Last 3 (child powershell)'
$powershellExe = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
if (-not (Test-Path -LiteralPath $powershellExe -PathType Leaf)) {
    $powershellExe = 'powershell.exe'
}
$escapedWorkspaceRoot = $workspaceRoot.Replace("'", "''")
$childCommand = "Set-Location -LiteralPath '$escapedWorkspaceRoot'; & .\scripts\verify.ps1 2>&1 | Select-Object -Last 3; if (`$LASTEXITCODE -ne 0) { exit `$LASTEXITCODE }; exit 0"
$previousSkipRegression = $env:HTTPX_VERIFY_SKIP_REGRESSION
$childExitCode = 1
$childTail = @()
$childError = ''
$previousErrorActionPreference = $ErrorActionPreference
$ErrorActionPreference = 'Continue'
$env:HTTPX_VERIFY_SKIP_REGRESSION = '1'
try {
    $childTail = @(& $powershellExe -NoProfile -ExecutionPolicy Bypass -Command $childCommand 2>&1)
    $childExitCode = $LASTEXITCODE
}
catch {
    $childError = $_.Exception.Message
}
finally {
    if ($null -eq $previousSkipRegression) {
        Remove-Item -Path 'Env:\HTTPX_VERIFY_SKIP_REGRESSION' -ErrorAction SilentlyContinue
    }
    else {
        $env:HTTPX_VERIFY_SKIP_REGRESSION = $previousSkipRegression
    }
    $ErrorActionPreference = $previousErrorActionPreference
}
$childTailText = (@($childTail | ForEach-Object { $_.ToString() }) -join "`n").Trim()
Write-Host ('[verify]   child in-process verify -> exit ' + $childExitCode)
Write-Host ('[verify]   tail: ' + (($childTailText -split "`r?`n" | Where-Object { $_ -ne '' }) -join ' / '))
if ($childExitCode -ne 0 -or $childTailText -notmatch '\[verify\] OK') {
    if ($childError -ne '') { [Console]::Error.WriteLine('[verify] regression error: ' + $childError) }
    [Console]::Error.WriteLine('[verify] FAILED: regression F-02 (in-process verify.ps1 with merged stderr), exit=' + $childExitCode)
    if ($childExitCode -eq 0) { exit 1 }
    exit $childExitCode
}

Write-Host ('[verify] OK: all ' + $steps.Count + ' baseline checks + 3 in-process merged-stderr regressions passed.')
exit 0
