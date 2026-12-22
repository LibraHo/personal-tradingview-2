param(
    [string]$NasHost = 'zspace-nas',
    [switch]$Setup,
    [switch]$OpenBrowser,
    [ValidateSet('chart','api')]
    [string]$Page = 'chart'
)
$ErrorActionPreference = 'Stop'
function Open-ReviewWindow {
    $chrome = @(
        "$env:ProgramFiles\Google\Chrome\Application\chrome.exe"
        "${env:ProgramFiles(x86)}\Google\Chrome\Application\chrome.exe"
        "$env:LOCALAPPDATA\Google\Chrome\Application\chrome.exe"
    ) | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
    if (-not $chrome) { throw '找不到 Chrome，无法打开验收专用窗口。' }

    # Match the certificate verified over SSH before starting this dedicated profile.
    $fingerprint = 'E2C865ED0CF4A3664EF0DCC638A6DA179008847EB3F64A9BDD1373945A681C9B'
    $client = [Net.Sockets.TcpClient]::new('127.0.0.1',28443)
    try {
        $tls = [Net.Security.SslStream]::new($client.GetStream(),$false,{
            param($sender,$cert,$chain,$errors)
            if ($errors -band [Net.Security.SslPolicyErrors]::RemoteCertificateNameMismatch) { return $false }
            $now = Get-Date
            return $cert -and $cert.NotBefore -le $now -and $cert.NotAfter -gt $now -and
                $cert.GetCertHashString([Security.Cryptography.HashAlgorithmName]::SHA256) -eq $fingerprint
        })
        $tls.ReadTimeout = 8000
        $tls.AuthenticateAsClient('127.0.0.1')
        $key = $tls.RemoteCertificate.PublicKey.ExportSubjectPublicKeyInfo()
        $pin = [Convert]::ToBase64String([Security.Cryptography.SHA256]::HashData($key))
    } finally {
        if ($tls) { $tls.Dispose() }
        $client.Dispose()
    }
    $url = 'https://127.0.0.1:28443/chart'
    if ($Page -eq 'api') { $url += '?settings=api' }
    $profile = Join-Path $env:LOCALAPPDATA 'NAS Market V2\ReviewChrome'
    Start-Process -FilePath $chrome -ArgumentList @(
        "--user-data-dir=`"$profile`"", '--no-first-run', '--no-default-browser-check',
        "--ignore-certificate-errors-spki-list=$pin", "--app=$url"
    )
}
if ($NasHost -notmatch '^[a-zA-Z0-9][a-zA-Z0-9.-]*$') { throw '请使用 SSH 别名。' }
$endpoint = ssh -o BatchMode=yes $NasHost 'docker inspect --format "{{.State.Health.Status}} {{.HostConfig.NetworkMode}} {{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}" nas-market-v2-review'
if ($LASTEXITCODE -ne 0 -or $endpoint -notmatch '^healthy nas-market-v2-review_review ([0-9.]+)$') {
    throw '请检查 V2 验收容器健康状态和隔离网络。'
}
$ip = [ipaddress]::Parse($Matches[1])
if ($Setup) {
    # getpass reads the interactive SSH terminal. No secret is placed on the command line.
    $setupScript = [IO.File]::ReadAllBytes((Join-Path $PSScriptRoot 'setup_review.py'))
    $source = [Convert]::ToBase64String($setupScript)
    $remote = "docker exec -it nas-market-v2-review python3 -c `"import base64;exec(base64.b64decode('$source'))`""
    ssh -tt -o BatchMode=yes $NasHost $remote
    if ($LASTEXITCODE -ne 0) { throw '验收平台初始化未完成。' }
}
$listeners = @(Get-NetTCPConnection -State Listen -LocalPort 28088,28443 -ErrorAction SilentlyContinue)
if ($listeners.Count) {
    if ($listeners.Count -eq 2 -and ($listeners.LocalAddress -ne '127.0.0.1').Count -eq 0) {
        $owner = Get-CimInstance Win32_Process -Filter "ProcessId=$($listeners[0].OwningProcess)"
        if ($owner.Name -eq 'ssh.exe' -and $listeners[0].OwningProcess -eq $listeners[1].OwningProcess -and
            $owner.CommandLine.Contains("127.0.0.1:28088:${ip}:8000") -and
            $owner.CommandLine.Contains("127.0.0.1:28443:${ip}:8443")) {
            Write-Host '已连接 V2 验收环境。'
            if ($OpenBrowser) { Open-ReviewWindow }
            return
        }
    }
    throw '本机验收端口被占用，请检查现有转发。'
}
if ($OpenBrowser) {
    $forward = Start-Process -FilePath 'ssh.exe' -WindowStyle Hidden -PassThru -ArgumentList @(
        '-N','-T','-o','BatchMode=yes','-o','ExitOnForwardFailure=yes','-o','ServerAliveInterval=30',
        '-L',"127.0.0.1:28088:${ip}:8000",'-L',"127.0.0.1:28443:${ip}:8443",$NasHost
    )
    for ($attempt=0; $attempt -lt 30; $attempt++) {
        Start-Sleep -Milliseconds 300
        if ($forward.HasExited) { throw '验收连接失败。' }
        $ports = @(Get-NetTCPConnection -State Listen -OwningProcess $forward.Id -LocalPort 28088,28443 -ErrorAction SilentlyContinue)
        if ($ports.Count -eq 2) {
            Open-ReviewWindow
            return
        }
    }
    throw '验收连接超时。'
}
Write-Host '验收看盘 http://127.0.0.1:28088/chart'
Write-Host '验收平台 https://127.0.0.1:28443/trade'
Write-Host '请保持窗口开启，按 Ctrl+C 断开。'
ssh -N -T -o BatchMode=yes -o ExitOnForwardFailure=yes -o ServerAliveInterval=30 -L "127.0.0.1:28088:${ip}:8000" -L "127.0.0.1:28443:${ip}:8443" $NasHost
exit $LASTEXITCODE
