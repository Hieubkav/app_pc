@echo off
chcp 65001 >nul
net session >nul 2>&1
if %errorlevel% neq 0 (
    powershell -NoProfile -Command "Start-Process -FilePath '%~f0' -Verb RunAs"
    exit /b
)

echo ============================================================
echo   GO SACH BLUESTACKS (GIAI PHONG ~15 GB O D: VA C:)
echo ============================================================
echo [1/4] Dung tien trinh & Task BlueStacks...
taskkill /F /IM HD-Player.exe >nul 2>&1
taskkill /F /IM HD-Agent.exe >nul 2>&1
taskkill /F /IM BlueStacks* >nul 2>&1
schtasks /Delete /F /TN "BlueStacksHelper_nxt" >nul 2>&1

echo [2/4] Chay trinh go cai dat BlueStacks 5...
if exist "C:\Program Files\BlueStacks_nxt\BlueStacksUninstaller.exe" (
    "C:\Program Files\BlueStacks_nxt\BlueStacksUninstaller.exe" -tmp
)

echo [3/4] Xoa sach du lieu con sot (~14.5 GB tren D: va C:)...
powershell -NoProfile -Command "foreach ($p in @('D:\BlueStacks_nxt','D:\BlueStacks X','C:\Program Files\BlueStacks_nxt','C:\ProgramData\BlueStacks_nxt','C:\ProgramData\Microsoft\Windows\Start Menu\Programs\BlueStacks 5.lnk','C:\ProgramData\Microsoft\Windows\Start Menu\Programs\BlueStacks Multi-Instance Manager.lnk','C:\ProgramData\Microsoft\Windows\Start Menu\Programs\BlueStacks Store')) { if (Test-Path $p) { Remove-Item $p -Recurse -Force -ErrorAction SilentlyContinue; Write-Host '  Da xoa:' $p -ForegroundColor Green } }"

echo [4/4] Hoan tat! Nhan phim bat ky de dong...
pause >nul
