# oheasy 실행기 (Windows PowerShell). bin/oheasy 와 같은 규칙:
# ~/.oheasy/bin 의 Rust 실행 파일 → 없으면 GitHub 릴리즈에서 받아 SHA256 확인 → 실패하면 파이썬판.
# `oheasy.ps1 resolve` 는 실행할 명령을 JSON 배열로만 출력한다(패널 mod용).
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$Dir = Split-Path -Parent $MyInvocation.MyCommand.Path
$Ver = ((Get-Content -Raw -Encoding UTF8 (Join-Path $Dir '..\.claude-plugin\plugin.json')) | ConvertFrom-Json).version
$Name = 'oheasy-x86_64-pc-windows-msvc.exe'
$Home2 = if ($env:OHEASY_HOME) { $env:OHEASY_HOME } else { Join-Path $env:USERPROFILE '.oheasy' }
$BinDir = Join-Path $Home2 'bin'
$B = Join-Path $BinDir "oheasy-$Ver-x86_64-pc-windows-msvc.exe"
$Fail = "$B.fail"
function Get-Cmd {
  if ($env:OHEASY_BIN) { return @($env:OHEASY_BIN) }
  if (-not (Test-Path $B) -and -not $env:OHEASY_NO_DOWNLOAD -and (-not (Test-Path $Fail) -or ((Get-Date) - (Get-Item $Fail).LastWriteTime).TotalMinutes -gt 10)) {
    try {
      New-Item -ItemType Directory -Force -Path $BinDir | Out-Null
      $Rel = "https://github.com/fivetaku/oheasy/releases/download/v$Ver"
      [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
      Invoke-WebRequest -UseBasicParsing -TimeoutSec 60 -Uri "$Rel/$Name" -OutFile "$B.part"
      $Sums = (Invoke-WebRequest -UseBasicParsing -TimeoutSec 30 -Uri "$Rel/SHA256SUMS").Content
      if ($Sums -is [byte[]]) { $Sums = [Text.Encoding]::UTF8.GetString($Sums) }
      $Want = ($Sums -split "`n" | Where-Object { $_ -match " $([regex]::Escape($Name))\s*$" } | ForEach-Object { ($_ -split ' ')[0] }) | Select-Object -First 1
      $Got = (Get-FileHash -Algorithm SHA256 "$B.part").Hash.ToLower()
      if ($Want -and $Want.ToLower() -eq $Got) { Move-Item -Force "$B.part" $B; Remove-Item -ErrorAction SilentlyContinue $Fail }
      else { Remove-Item -ErrorAction SilentlyContinue "$B.part"; Set-Content -Path $Fail -Value '' }
    } catch { Remove-Item -ErrorAction SilentlyContinue "$B.part"; Set-Content -Path $Fail -Value '' }
  }
  if (Test-Path $B) { return @($B) }
  foreach ($p in @('python', 'py', 'python3')) {
    $c = Get-Command $p -ErrorAction SilentlyContinue
    if ($c) { return @($c.Source, (Join-Path $Dir 'py\oheasy.py')) }
  }
  return @()
}
$Cmd = @(Get-Cmd)
if ($args.Count -ge 1 -and $args[0] -eq 'resolve') { ConvertTo-Json -Compress @($Cmd); exit 0 }
if ($Cmd.Count -eq 0) { Write-Output '{"error":"no_runtime","next":"oheasy 실행 파일을 받지 못했고 Python 3도 없다."}'; exit 1 }
$Exe = $Cmd[0]; $Rest = @($Cmd | Select-Object -Skip 1) + @($args)
& $Exe @Rest
exit $LASTEXITCODE
