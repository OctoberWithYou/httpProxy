#requires -Version 5.1
<#
.SYNOPSIS
    Cargo toolchain wrapper for the httpProxy Rust workspace (WP-00).

.DESCRIPTION
    In the harness environment CARGO_HOME / RUSTUP_HOME point at directories that
    do not exist and cargo is not on PATH, while the real toolchain lives under
    D:\user\application\.cargo and D:\user\application\.rustup.

    This wrapper forces the real locations, prepends the cargo bin directory to
    PATH, forwards every argument to cargo.exe and exits with cargo's exit code.
    If the fixed locations are missing (other machines / CI), it falls back to a
    cargo executable found on PATH and prints a notice.

    Windows PowerShell 5.1 compatibility (t6 F-01): cargo writes progress such as
    "Finished `dev` profile ..." to stderr. With $ErrorActionPreference = 'Stop',
    an in-process call that merges or captures stderr (& .\scripts\cargo.ps1 ...
    2>&1 | ...) turns that stderr into a terminating NativeCommandError and a
    successful build looks like a failure. The native cargo invocation therefore
    runs inside a local $ErrorActionPreference = 'Continue' scope (restored in
    finally); success/failure is decided only by cargo's own exit code, which is
    returned unchanged as this script's exit code. Both the fixed-toolchain and
    the PATH fallback branches follow this rule.

.EXAMPLE
    powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 check --workspace
    & .\scripts\cargo.ps1 test -p httpx-types
    & .\scripts\cargo.ps1 check --workspace 2>&1 | Select-Object -Last 2
#>
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$toolchainRoot = 'D:\user\application'
$cargoHome = Join-Path $toolchainRoot '.cargo'
$rustupHome = Join-Path $toolchainRoot '.rustup'
$cargoBin = Join-Path $cargoHome 'bin'
$cargoExe = Join-Path $cargoBin 'cargo.exe'

$hasFixedToolchain = (Test-Path -LiteralPath $cargoExe -PathType Leaf) -and (Test-Path -LiteralPath $rustupHome -PathType Container)

if ($hasFixedToolchain) {
    $env:CARGO_HOME = $cargoHome
    $env:RUSTUP_HOME = $rustupHome

    $cargoBinOnPath = $false
    if ($null -ne $env:Path -and $env:Path.Length -gt 0) {
        foreach ($entry in ($env:Path -split ';')) {
            if ($entry.TrimEnd('\') -ieq $cargoBin.TrimEnd('\')) {
                $cargoBinOnPath = $true
                break
            }
        }
    }
    if (-not $cargoBinOnPath) {
        if ($null -ne $env:Path -and $env:Path.Length -gt 0) {
            $env:Path = $cargoBin + ';' + $env:Path
        }
        else {
            $env:Path = $cargoBin
        }
    }

    # Why: cargo reports successful progress on stderr; 'Stop' would turn that into a
    # NativeCommandError when the caller merges stderr in-process. Keep 'Continue' only
    # around the native call and restore the caller's preference afterwards.
    $previousErrorActionPreference = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        & $cargoExe @args
        $cargoExitCode = $LASTEXITCODE
    }
    finally {
        $ErrorActionPreference = $previousErrorActionPreference
    }
    # Exit code is propagated verbatim: 0 on success, cargo's non-zero code on failure
    # (for example 101 for an unknown package or a compile error).
    exit $cargoExitCode
}

# Portable fallback: fixed toolchain not present, use cargo from PATH.
$fallback = Get-Command -Name 'cargo' -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
if ($null -eq $fallback) {
    [Console]::Error.WriteLine("[cargo.ps1] Fixed toolchain not found ('$cargoExe' / '$rustupHome') and no 'cargo' executable is on PATH.")
    [Console]::Error.WriteLine('[cargo.ps1] Install the Rust stable toolchain (>= 1.100) or make cargo available on PATH, then retry.')
    exit 127
}

[Console]::Error.WriteLine("[cargo.ps1] NOTICE: fixed toolchain not found ('$cargoExe' / '$rustupHome'); falling back to '$($fallback.Source)' from PATH.")
# Same stderr / exit-code handling as the fixed-toolchain branch above.
$previousErrorActionPreference = $ErrorActionPreference
$ErrorActionPreference = 'Continue'
try {
    & $fallback.Source @args
    $cargoExitCode = $LASTEXITCODE
}
finally {
    $ErrorActionPreference = $previousErrorActionPreference
}
exit $cargoExitCode
