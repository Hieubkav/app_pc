@echo off
chcp 65001 >nul
net session >nul 2>&1
if %errorlevel% neq 0 (
    powershell -NoProfile -Command "Start-Process -FilePath '%~f0' -Verb RunAs"
    exit /b
)
powershell -NoProfile -Command ^
  "foreach ($s in @('DiagTrack','XTU3SERVICE','SysMain','HpTouchpointAnalyticsService')) { Set-Service -Name $s -StartupType Automatic -ErrorAction SilentlyContinue; Start-Service -Name $s -ErrorAction SilentlyContinue };" ^
  "Remove-ItemProperty -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\System' -Name 'EnableMmx' -ErrorAction SilentlyContinue;" ^
  "Write-Host 'Da khoi phuc lai cac service va Phone Link!' -ForegroundColor Green; Start-Sleep 2"
