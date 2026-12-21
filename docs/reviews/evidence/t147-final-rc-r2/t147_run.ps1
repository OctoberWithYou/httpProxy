param(
  [Parameter(Mandatory=$true)][string]$Name,
  [Parameter(Mandatory=$true)][string]$Script,
  [string]$ArgLine = ''
)
# TSE t147 gate runner: runs one script/step serially, captures raw stdout/stderr, records exit code + elapsed.
$ErrorActionPreference = 'Stop'
$root = 'D:\proxy\new'
$ev = Join-Path $root 'docs\reviews\evidence\t147-final-rc-r2'
$logs = Join-Path $ev 'logs'
New-Item -ItemType Directory -Force -Path $logs | Out-Null
$out = Join-Path $logs "$Name.out.log"
$err = Join-Path $logs "$Name.err.log"
$exe = 'powershell.exe'
$scriptPath = if ($Script -match '[\\/:]') { $Script } else { Join-Path $root $Script }
$extra = @($ArgLine -split '\s+' | Where-Object { $_ -ne '' })
$argList = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', $scriptPath) + $extra
$sw = [System.Diagnostics.Stopwatch]::StartNew()
$p = Start-Process -FilePath $exe -ArgumentList $argList -WorkingDirectory $root -PassThru -NoNewWindow -Wait -RedirectStandardOutput $out -RedirectStandardError $err
$sw.Stop()
$code = $p.ExitCode
$line = "{0} exit={1} seconds={2} out={3} err={4}" -f $Name, $code, $sw.Elapsed.TotalSeconds.ToString('0.00'), $out, $err
Add-Content -LiteralPath (Join-Path $ev 'gates-results.txt') -Value $line -Encoding utf8
Write-Output $line