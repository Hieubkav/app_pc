$ErrorActionPreference = 'Continue'
Write-Host "=================================================================" -ForegroundColor Cyan
Write-Host "  GO SACH APP NHOM 1 + BUILD TOOLS 2019 + SURFSHARK + XBOX SVC" -ForegroundColor Cyan
Write-Host "=================================================================" -ForegroundColor Cyan

$freeBefore = (Get-PSDrive C,D,E | Measure-Object Free -Sum).Sum / 1GB

function Run-Step($label, [scriptblock]$action) {
    Write-Host "`n>> $label" -ForegroundColor Yellow
    try {
        & $action
        Write-Host "   [OK]" -ForegroundColor Green
    } catch {
        Write-Host "   [!] $($_.Exception.Message)" -ForegroundColor Red
    }
}

# 1. Surfshark + Avira Endpoint Protection SDK (~2.2 GB)
Run-Step "Go Avira Endpoint Protection SDK & Surfshark (~1.5-2.2 GB)" {
    Get-Process Surfshark*, *EndpointProtection* -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
    $sdk = "C:\Program Files\Surfshark\Endpoint Protection SDK\endpointprotection.exe"
    if (Test-Path $sdk) {
        Start-Process $sdk -ArgumentList "uninstallSdk" -Wait -NoNewWindow -ErrorAction SilentlyContinue
    }
    Start-Process "msiexec.exe" -ArgumentList "/x {1E18BEE3-3F4F-4C1F-B8AA-A9EB021F1DCC} /qn /norestart" -Wait -NoNewWindow
    Remove-Item "C:\Program Files\Surfshark" -Recurse -Force -ErrorAction SilentlyContinue
}

# 2. Visual Studio Build Tools 2019 (~2-4 GB, GIU NGUYEN 2022!)
Run-Step "Go Visual Studio Build Tools 2019 (giu nguyen 2022 cho Rust)..." {
    $vsSetup = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\setup.exe"
    $vs2019  = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\2019\BuildTools"
    if ((Test-Path $vsSetup) -and (Test-Path $vs2019)) {
        Start-Process $vsSetup -ArgumentList "uninstall --installPath `"$vs2019`" --quiet --norestart" -Wait -NoNewWindow
    } else {
        Write-Host "   Da go tu truoc." -ForegroundColor DarkGray
    }
}

# 3. Microsoft OneDrive (~601 MB, KHONG xoa file trong OneDrive\Desktop!)
Run-Step "Go Microsoft OneDrive (an toan - giu nguyen file Desktop local)" {
    Get-Process OneDrive* -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
    $od = Get-ChildItem "C:\Program Files\Microsoft OneDrive" -Recurse -Filter "OneDriveSetup.exe" -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($od) {
        Start-Process $od.FullName -ArgumentList "/uninstall /removeonedrive /allusers" -Wait -NoNewWindow
    }
}

# 4. Java 8 Update 401 + Java Auto Updater + Avast Update Helper + Xbox Service
Run-Step "Go Java 8, Java Auto Updater, Avast Update Helper, Xbox Service" {
    foreach ($guid in @(
        '{71024AE4-039E-4CA4-87B4-2F64180401F0}', # Java 8 Update 401
        '{4A03706F-666A-4037-7777-5F2748764D10}', # Java Auto Updater
        '{19C3AB22-3718-4E4D-B203-242F5001565B}', # Avast Update Helper
        '{41D9BD44-575B-40EC-A6BD-8367F49EFD75}'  # Xbox Service
    )) {
        Start-Process "msiexec.exe" -ArgumentList "/x $guid /qn /norestart" -Wait -NoNewWindow
    }
}

# 5. WinRAR 5.00 + MightyParty + FPlus (plus24h.com) + E:\Old win
Run-Step "Go WinRAR 5.00, MightyParty, FPlus va xoa E:\Old win" {
    if (Test-Path "C:\Program Files\WinRAR\uninstall.exe") {
        Start-Process "C:\Program Files\WinRAR\uninstall.exe" -ArgumentList "/S" -Wait -NoNewWindow
    }
    if (Test-Path "D:\MightyParty\uninst.exe") {
        Start-Process "D:\MightyParty\uninst.exe" -ArgumentList "/S" -Wait -NoNewWindow
    }
    Remove-Item "D:\MightyParty", "C:\Program Files (x86)\plus24h.com" -Recurse -Force -ErrorAction SilentlyContinue
    Remove-Item "HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\7e2da579-4451-4dcc-8ee4-b89442a22861" -Force -ErrorAction SilentlyContinue

    if (Test-Path "E:\Old win") {
        takeown /F "E:\Old win" /R /D Y | Out-Null
        icacls "E:\Old win" /grant Administrators:F /T /C /Q | Out-Null
        Remove-Item "E:\Old win" -Recurse -Force -ErrorAction SilentlyContinue
    }
}

# 6. Go not GamingServices / Xbox / YourPhone (Admin/AllUsers) & tat han 8 service Xbox/Gaming
Run-Step "Go GamingServices & tat sach 8 service Xbox/Gaming chay nen 24/7" {
    foreach ($pat in @('Microsoft.GamingServices','Microsoft.YourPhone','Microsoft.Edge.GameAssist','Microsoft.Xbox*','Microsoft.BingNews','Microsoft.BingWeather','Microsoft.Windows.DevHome','Microsoft.PowerAutomateDesktop')) {
        Get-AppxPackage -AllUsers -Name $pat -ErrorAction SilentlyContinue | Remove-AppxPackage -AllUsers -ErrorAction SilentlyContinue
        Get-AppxProvisionedPackage -Online -ErrorAction SilentlyContinue | Where-Object { $_.DisplayName -like $pat } | Remove-AppxProvisionedPackage -Online -ErrorAction SilentlyContinue | Out-Null
    }
    foreach ($svc in @('GamingServices','GamingServicesNet','XboxService','GameInputRedistService','XblAuthManager','XblGameSave','XboxGipSvc','XboxNetApiSvc')) {
        $s = Get-Service -Name $svc -ErrorAction SilentlyContinue
        if ($s) {
            Stop-Service -Name $svc -Force -ErrorAction SilentlyContinue
            Set-Service -Name $svc -StartupType Disabled -ErrorAction SilentlyContinue
            Write-Host "   Disabled service: $svc" -ForegroundColor DarkGreen
        }
    }
}

$freeAfter = (Get-PSDrive C,D,E | Measure-Object Free -Sum).Sum / 1GB
$saved = [math]::Round($freeAfter - $freeBefore, 2)
Write-Host "`n=================================================================" -ForegroundColor Cyan
Write-Host ("  HOAN TAT! Giai phong them: +{0} GB SSD (C+D+E)!" -f $saved) -ForegroundColor Green
Write-Host "  (Giu nguyen 100% Build Tools 2022, Nhom 4 & file OneDrive\Desktop)" -ForegroundColor Gray
Write-Host "=================================================================" -ForegroundColor Cyan
Write-Host "`nNhan phim bat ky de dong cua so..." -ForegroundColor Yellow
$null = $Host.UI.RawUI.ReadKey("NoEcho,IncludeKeyDown")
