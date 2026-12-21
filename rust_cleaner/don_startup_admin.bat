@echo off
chcp 65001 >nul
net session >nul 2>&1
if %errorlevel% neq 0 (
    powershell -NoProfile -Command "Start-Process -FilePath '%~f0' -Verb RunAs"
    exit /b
)

echo [1/3] Xoa Java Auto Updater khoi HKLM Run...
reg delete "HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run" /v "SunJavaUpdateSched" /f >nul 2>&1

echo [2/3] Tat cac Task OneDrive & Opera Autoupdate...
powershell -NoProfile -Command "Get-ScheduledTask | Where-Object { $_.TaskName -like 'OneDrive*' -or $_.TaskName -like 'Opera scheduled Autoupdate*' } | Disable-ScheduledTask -ErrorAction SilentlyContinue | Out-Null"

echo [3/3] Dung tien trinh OneDrive dang chay (neu co)...
taskkill /F /IM OneDrive.exe >nul 2>&1
taskkill /F /IM OneDrive.Sync.Service.exe >nul 2>&1

echo.
echo Xong sach! Cua so tu dong sau 2 giay...
timeout /t 2 >nul
