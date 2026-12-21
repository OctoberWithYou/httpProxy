#requires -Version 5.1
<#
.SYNOPSIS
  End-to-end smoke for httpx-server + httpx-client (WP-11).
.DESCRIPTION
  Runs from new/: builds real binaries, starts a temporary Python target, server and client,
  logs in with the default admin credentials, creates/starts an instance, verifies the client
  connects, performs one HTTPS proxy GET expecting 200, stops the instance and cleans up.
  Prints SMOKE OK and exits 0 on success; any failure exits non-zero and keeps logs path in output.
#>
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location -LiteralPath $root
$cargo = Join-Path $root 'scripts\cargo.ps1'
$ErrorActionPreference = 'Continue'
& $cargo build -p httpx-server -p httpx-client
$buildCode = $LASTEXITCODE
$ErrorActionPreference = 'Stop'
if ($buildCode -ne 0) { [Console]::Error.WriteLine("SMOKE FAILED: build exit $buildCode"); exit $buildCode }
$serverExe = Join-Path $root 'target\debug\httpx-server.exe'
$clientExe = Join-Path $root 'target\debug\httpx-client.exe'
if (-not (Test-Path -LiteralPath $serverExe) -or -not (Test-Path -LiteralPath $clientExe)) {
    [Console]::Error.WriteLine('SMOKE FAILED: binaries missing'); exit 1
}
function Get-FreePort {
    $listener = New-Object System.Net.Sockets.TcpListener([System.Net.IPAddress]::Loopback, 0)
    $listener.Start()
    try { return ([System.Net.IPEndPoint]$listener.LocalEndpoint).Port } finally { $listener.Stop() }
}
$adminPort = Get-FreePort
$proxyPort = Get-FreePort
$tunnelPort = Get-FreePort
$targetPort = Get-FreePort
$tempDir = Join-Path $env:TEMP ('httpx-smoke-' + [guid]::NewGuid().ToString('N'))
$dataDir = Join-Path $tempDir 'data'
$targetDir = Join-Path $tempDir 'target'
New-Item -ItemType Directory -Path $dataDir, $targetDir -Force | Out-Null
$statePath = Join-Path $tempDir 'state.json'
$targetPy = Join-Path $tempDir 'target.py'
$apiPy = Join-Path $tempDir 'api.py'
$targetScript = @'
import http.server, sys
class H(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        body = b'SMOKE TARGET OK'
        self.send_response(200)
        self.send_header('Content-Type', 'text/plain')
        self.send_header('Content-Length', str(len(body)))
        self.end_headers()
        self.wfile.write(body)
    def log_message(self, *args):
        pass
http.server.ThreadingHTTPServer(('127.0.0.1', int(sys.argv[1])), H).serve_forever()
'@
$apiScript = @'
import http.client, json, ssl, sys, time
admin_port, proxy_port, tunnel_port, target_port, state_path, action = (
    int(sys.argv[1]), int(sys.argv[2]), int(sys.argv[3]), int(sys.argv[4]), sys.argv[5], sys.argv[6])
ctx = ssl._create_unverified_context()
def request(port, method, path, body=None, headers=None):
    conn = http.client.HTTPSConnection('127.0.0.1', port, context=ctx, timeout=10)
    h = dict(headers or {})
    payload = None
    if body is not None:
        payload = json.dumps(body).encode('utf-8')
        h['Content-Type'] = 'application/json'
    conn.request(method, path, body=payload, headers=h)
    r = conn.getresponse()
    data = r.read()
    result = (r.status, r.getheader('Set-Cookie'), data)
    conn.close()
    return result
def login():
    st, cookie, data = request(admin_port, 'POST', '/api/auth/login', {'username': 'admin', 'password': 'Liang12123'})
    assert st == 200, ('login', st, data)
    obj = json.loads(data)
    return cookie.split(';')[0], obj['csrfToken']
def api(method, path, body, session):
    cookie, csrf = session
    headers = {'Cookie': cookie}
    if method not in ('GET', 'HEAD'):
        headers['X-CSRF-Token'] = csrf
    st, _, data = request(admin_port, method, path, body, headers)
    assert st in (200, 201, 204), (method, path, st, data[:400])
    return json.loads(data) if data else None
if action == 'init':
    session = login()
    cfg = api('GET', '/api/config', None, session)
    assert 'adminPort' in cfg['values'] and cfg['effective']['adminPort'] == admin_port, cfg['effective']
    inst = api('POST', '/api/instances', {
        'name': 'smoke', 'proxyPort': proxy_port, 'tunnelPort': tunnel_port,
        'targetScheme': 'http', 'targetHost': '127.0.0.1', 'targetPort': target_port,
    }, session)
    iid = inst['id']
    started = api('POST', '/api/instances/' + iid + '/start', None, session)
    assert started['status']['state'] == 'running', started['status']
    state = {'cookie': session[0], 'csrf': session[1], 'id': iid, 'token': started['tunnelToken']}
    open(state_path, 'w', encoding='utf-8').write(json.dumps(state))
    print('SMOKE STAGE init OK id=' + iid)
elif action == 'check':
    state = json.loads(open(state_path, encoding='utf-8').read())
    session = (state['cookie'], state['csrf'])
    deadline = time.time() + 25
    view = None
    while time.time() < deadline:
        view = api('GET', '/api/instances/' + state['id'], None, session)
        if view['status']['connectedClients'] >= 1:
            break
        time.sleep(0.5)
    assert view is not None and view['status']['connectedClients'] >= 1, ('client did not connect', view)
    st, _, data = request(proxy_port, 'GET', '/', headers={})
    assert st == 200, ('proxy GET', st, data[:300])
    assert b'SMOKE TARGET OK' in data, data[:300]
    stopped = api('POST', '/api/instances/' + state['id'] + '/stop', None, session)
    assert stopped['status']['state'] == 'stopped', stopped['status']
    assert stopped['status']['connectedClients'] == 0, stopped['status']
    print('SMOKE STAGE check OK connectedClients=' + str(view['status']['connectedClients']) + ' proxyStatus=' + str(st))
else:
    raise SystemExit('unknown action')
'@
[System.IO.File]::WriteAllText($targetPy, $targetScript, (New-Object System.Text.UTF8Encoding($false)))
[System.IO.File]::WriteAllText($apiPy, $apiScript, (New-Object System.Text.UTF8Encoding($false)))
$python = 'python'
$procs = @()
$ok = $false
try {
    $targetOut = Join-Path $tempDir 'target.out.log'
    $targetErr = Join-Path $tempDir 'target.err.log'
    $procs += Start-Process -FilePath $python -ArgumentList @($targetPy, [string]$targetPort) -PassThru -WindowStyle Hidden -RedirectStandardOutput $targetOut -RedirectStandardError $targetErr
    $serverOut = Join-Path $tempDir 'server.out.log'
    $serverErr = Join-Path $tempDir 'server.err.log'
    $procs += Start-Process -FilePath $serverExe -ArgumentList @('--data-dir', $dataDir, '--admin-bind', '127.0.0.1', '--admin-port', [string]$adminPort, '--static-dir', (Join-Path $root 'web\out')) -PassThru -WindowStyle Hidden -RedirectStandardOutput $serverOut -RedirectStandardError $serverErr
    $ready = $false
    $probe = @"
import ssl, http.client, sys, time
ctx = ssl._create_unverified_context()
deadline = time.time() + 30
while time.time() < deadline:
    try:
        c = http.client.HTTPSConnection('127.0.0.1', $adminPort, context=ctx, timeout=2)
        c.request('GET', '/api/health')
        r = c.getresponse(); data = r.read(); c.close()
        if r.status == 200:
            print('HEALTH OK ' + data.decode()); sys.exit(0)
    except Exception:
        pass
    time.sleep(0.3)
sys.exit(1)
"@
    $probeFile = Join-Path $tempDir 'probe.py'
    [System.IO.File]::WriteAllText($probeFile, $probe, (New-Object System.Text.UTF8Encoding($false)))
    $ErrorActionPreference = 'Continue'
    & $python $probeFile
    if ($LASTEXITCODE -eq 0) { $ready = $true }
    $ErrorActionPreference = 'Stop'
    if (-not $ready) { throw ('server health timeout; logs at ' + $tempDir) }
    $ErrorActionPreference = 'Continue'
    & $python $apiPy $adminPort $proxyPort $tunnelPort $targetPort $statePath 'init'
    $initCode = $LASTEXITCODE
    $ErrorActionPreference = 'Stop'
    if ($initCode -ne 0) { throw ('init failed; logs at ' + $tempDir) }
    $state = Get-Content -LiteralPath $statePath -Raw -Encoding UTF8 | ConvertFrom-Json
    $clientOut = Join-Path $tempDir 'client.out.log'
    $clientErr = Join-Path $tempDir 'client.err.log'
    $procs += Start-Process -FilePath $clientExe -ArgumentList @('--server-host', '127.0.0.1', '--server-port', [string]$tunnelPort, '--token', [string]$state.token, '--insecure', '--client-id', 'smoke') -PassThru -WindowStyle Hidden -RedirectStandardOutput $clientOut -RedirectStandardError $clientErr
    $ErrorActionPreference = 'Continue'
    & $python $apiPy $adminPort $proxyPort $tunnelPort $targetPort $statePath 'check'
    $checkCode = $LASTEXITCODE
    $ErrorActionPreference = 'Stop'
    if ($checkCode -ne 0) { throw ('check failed; logs at ' + $tempDir) }
    $ok = $true
}
catch {
    [Console]::Error.WriteLine('SMOKE FAILED: ' + $_.Exception.Message)
    if (Test-Path -LiteralPath (Join-Path $tempDir 'server.err.log')) { Get-Content -LiteralPath (Join-Path $tempDir 'server.err.log') -Tail 30 | ForEach-Object { [Console]::Error.WriteLine($_) } }
}
finally {
    foreach ($p in $procs) {
        try { if ($p -and -not $p.HasExited) { Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue } } catch { }
    }
    Start-Sleep -Milliseconds 400
    if ($ok) {
        try { Remove-Item -LiteralPath $tempDir -Recurse -Force -ErrorAction SilentlyContinue } catch { }
    }
}
if ($ok) { Write-Output 'SMOKE OK'; exit 0 } else { exit 1 }
