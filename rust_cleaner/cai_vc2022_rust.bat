@echo off
chcp 65001 >nul
net session >nul 2>&1
if %errorlevel% neq 0 (
    powershell -NoProfile -Command "Start-Process -FilePath '%~f0' -Verb RunAs"
    exit /b
)

echo =================================================================
echo   CAI DUY NHAT GOI C++ (VC.Tools.x86.x64) VAO BUILD TOOLS 2022
echo   (Windows 10 SDK da co san, chi can goi MSVC 2022 moi cho Rust)
echo =================================================================
"C:\Program Files (x86)\Microsoft Visual Studio\Installer\setup.exe" modify --installPath "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools" --add Microsoft.VisualStudio.Component.VC.Tools.x86.x64 --quiet --norestart

echo.
echo [2/2] Dang build va cap nhat RustCleaner v2.2 Release...
set "PATH=%LOCALAPPDATA%\Microsoft\WinGet\Packages\Mozilla.sccache_Microsoft.Winget.Source_8wekyb3d8bbwe\sccache-v0.21.0-x86_64-pc-windows-msvc;%USERPROFILE%\.cargo\bin;%PATH%"
set "SCCACHE_DIR=E:\.sccache"
set "SCCACHE_CACHE_SIZE=10G"
cd /d "E:\stondy\app_PC\rust_cleaner"
cargo build --release
if %errorlevel% neq 0 (
    echo [!] Build loi, hay chup man hinh nay gui lai cho minh!
    pause
    exit /b 1
)

taskkill /F /IM RustCleaner.exe >nul 2>&1
copy /Y "E:\stondy\app_PC\rust_cleaner\target\release\rust_cleaner.exe" "E:\stondy\app_PC\rust_cleaner\RustCleaner.exe" >nul
echo.
echo [OK] XONG 100%%! Da cai MSVC 2022 chuan & build xong RustCleaner v2.2!
start "" "E:\stondy\app_PC\rust_cleaner\RustCleaner.exe"
pause
