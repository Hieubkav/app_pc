$ErrorActionPreference = 'Continue'
Write-Host "==========================================================" -ForegroundColor Cyan
Write-Host "  TOI UU WINDOWS DEFENDER (DEV) & TAT SERVICE NEN THUA" -ForegroundColor Cyan
Write-Host "==========================================================" -ForegroundColor Cyan

# 1. Windows Defender Exclusions cho thu muc code/build (an toan theo chuan Dev Drive)
Write-Host "`n[1/3] Them loai tru Windows Defender cho 11 thu muc dev..." -ForegroundColor Yellow
$devPaths = @(
    'E:\stondy',
    'E:\cty',
    'E:\mini-app',
    'E:\NextJS',
    'E:\Laravel',
    'C:\Users\VTOS\.cargo',
    'C:\Users\VTOS\.rustup',
    'C:\Users\VTOS\.bun',
    'C:\Users\VTOS\AppData\Local\npm-cache',
    'C:\Users\VTOS\AppData\Roaming\npm-cache',
    'C:\Users\VTOS\AppData\Local\pip\cache'
)

foreach ($p in $devPaths) {
    if (Test-Path $p) {
        try {
            Add-MpPreference -ExclusionPath $p -ErrorAction Stop
            Write-Host "  [OK] Da loai tru: $p" -ForegroundColor Green
        } catch {
            Write-Host "  [!] Khong them duoc $p : $($_.Exception.Message)" -ForegroundColor Red
        }
    }
}

# 2. Tat cac Service nen thua (DiagTrack, XTU3SERVICE, SysMain, HpTouchpointAnalyticsService)
Write-Host "`n[2/3] Dung va vo hieu hoa Service nen thua..." -ForegroundColor Yellow
$services = @(
    'DiagTrack',
    'XTU3SERVICE',
    'SysMain',
    'HpTouchpointAnalyticsService'
)

foreach ($svc in $services) {
    $s = Get-Service -Name $svc -ErrorAction SilentlyContinue
    if ($null -ne $s) {
        try {
            if ($s.Status -ne 'Stopped') {
                Stop-Service -Name $svc -Force -ErrorAction SilentlyContinue
            }
            Set-Service -Name $svc -StartupType Disabled -ErrorAction Stop
            Write-Host "  [OK] Da tat & Disabled: $svc ($($s.DisplayName))" -ForegroundColor Green
        } catch {
            Write-Host "  [!] Loi khi tat $svc : $($_.Exception.Message)" -ForegroundColor Red
        }
    } else {
        Write-Host "  [-] Khong tim thay service: $svc" -ForegroundColor DarkGray
    }
}

# 3. Chan Phone Link / CrossDevice tu chay nen + don luon 4 muc Startup Admin cu (neu con)
Write-Host "`n[3/3] Tat Phone Link / CrossDevice chay nen & Java Updater..." -ForegroundColor Yellow
$policySys = 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\System'
New-Item -Path $policySys -Force | Out-Null
Set-ItemProperty -Path $policySys -Name 'EnableMmx' -Value 0 -Type DWord -Force -ErrorAction SilentlyContinue

Get-Process PhoneExperienceHost, CrossDeviceService, CrossDeviceResume -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue

# Don not Java Updater & OneDrive/Opera tasks neu chua chay don_startup_admin.bat
Remove-ItemProperty -Path 'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run' -Name 'SunJavaUpdateSched' -Force -ErrorAction SilentlyContinue
Get-ScheduledTask -ErrorAction SilentlyContinue | Where-Object {
    $_.TaskName -like 'OneDrive*' -or $_.TaskName -like 'Opera scheduled Autoupdate*'
} | Disable-ScheduledTask -ErrorAction SilentlyContinue | Out-Null

# Kiem chung & luu log
Write-Host "`n=== KIEM CHUNG KET QUA ===" -ForegroundColor Cyan
$ex = (Get-MpPreference).ExclusionPath
Write-Host ("Tong so thu muc Defender dang loai tru: " + ($ex | Measure-Object).Count) -ForegroundColor Green
Get-Service DiagTrack, XTU3SERVICE, SysMain, HpTouchpointAnalyticsService -ErrorAction SilentlyContinue |
    Select-Object Name, Status, StartType | Format-Table -AutoSize

Write-Host "`nHoan tat! Nhan phim bat ky de dong cua so..." -ForegroundColor Green
$null = $Host.UI.RawUI.ReadKey("NoEcho,IncludeKeyDown")
