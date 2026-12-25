# Opens and cancels the overlay a few times and prints how long each took, then checks idle CPU use.
param([string]$Prof)
$exe = Join-Path (Split-Path $PSScriptRoot) 'target\release\cut.exe'; $log = Join-Path $Prof 'speed.log'
Remove-Item $log -ErrorAction SilentlyContinue
# a stray click may take a snip: it must only ever be copied
@{ dest = 'Copy'; print_screen = $false; win_shift_s = $false } | ConvertTo-Json | Set-Content (Join-Path $Prof 'settings.json')
$env:CUT_DATA = $Prof; $env:CUT_LOG = $log
$w = New-Object -ComObject WScript.Shell
$p = Start-Process $exe '--background' -PassThru; Start-Sleep 1.5
1..4 | ForEach-Object { Start-Process $exe '--snip' -Wait; Start-Sleep -Milliseconds 700; $w.SendKeys('{ESC}'); Start-Sleep -Milliseconds 400 }
Get-Content $log
$p.Refresh(); $a = $p.TotalProcessorTime.TotalMilliseconds; Start-Sleep 5; $p.Refresh()
"idle: $([math]::Round($p.TotalProcessorTime.TotalMilliseconds - $a)) ms of processor in 5 s, $([math]::Round($p.PrivateMemorySize64/1MB)) MB"
Stop-Process $p
