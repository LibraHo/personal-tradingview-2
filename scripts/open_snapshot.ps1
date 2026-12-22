param(
    [string]$NasHost = 'zspace-nas',
    [ValidateRange(1024,65535)][int]$LocalPort = 18088
)
$ErrorActionPreference = 'Stop'
if ($NasHost -notmatch '^[a-zA-Z0-9][a-zA-Z0-9.-]*$') { throw '请使用 SSH 主机别名。' }
$endpoint = ssh -o BatchMode=yes $NasHost 'docker inspect --format "{{.State.Running}} {{.HostConfig.NetworkMode}} {{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}" nas-market-v2-trial'
if ($LASTEXITCODE -ne 0 -or $endpoint -notmatch '^true nas-market-v2-trial_offline ([0-9.]+)$') {
    throw 'V2 快照容器未启动或隔离网络不匹配。'
}
$address = [ipaddress]::Parse($Matches[1])
$mapping = "127.0.0.1:${LocalPort}:${address}:8000"
Write-Host "只读看盘 http://127.0.0.1:$LocalPort/chart ，按 Ctrl+C 关闭本次转发。"
ssh -N -T -o BatchMode=yes -o ExitOnForwardFailure=yes -o ServerAliveInterval=30 -L $mapping $NasHost
exit $LASTEXITCODE
