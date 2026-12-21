@echo off
chcp 65001 >nul
:: Tự xin quyền Admin (UAC) 1 lần để gỡ SweepRamWatch cũ và cài RustCleanerGuard tự chạy Admin
net session >nul 2>&1
if %errorlevel% neq 0 (
    powershell -NoProfile -Command "Start-Process -FilePath '%~f0' -Verb RunAs"
    exit /b
)

echo [1/3] Dang dung va xoa Task cu SweepRamWatch...
schtasks /End /TN "SweepRamWatch" >nul 2>&1
schtasks /Delete /F /TN "SweepRamWatch" >nul 2>&1

echo [2/3] Dang cai Task tu chay Admin: RustCleanerGuard (--minimized)...
schtasks /Create /F /TN "RustCleanerGuard" /SC ONLOGON /RL HIGHEST /TR "\"E:\stondy\app_PC\rust_cleaner\RustCleaner.exe\" --minimized"

echo [3/3] Dang mo RustCleaner.exe voi quyen Admin...
start "" "E:\stondy\app_PC\rust_cleaner\RustCleaner.exe"

echo.
echo Hoan tat! Cua so nay se tu dong sau 3 giay...
timeout /t 3 >nul
