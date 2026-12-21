$ErrorActionPreference = 'Stop'
Write-Host "==========================================================" -ForegroundColor Cyan
Write-Host "  CHUYEN PAGEFILE.SYS SANG O NVME E: (8 GB - 24 GB)" -ForegroundColor Cyan
Write-Host "==========================================================" -ForegroundColor Cyan

$memKey = 'HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management'
$before = (Get-ItemProperty -Path $memKey -Name 'PagingFiles' -ErrorAction SilentlyContinue).PagingFiles
Write-Host ("Truoc khi doi: " + ($before -join ', ')) -ForegroundColor DarkGray

# Tat tu dong quan ly pagefile (neu dang bat)
$cs = Get-CimInstance Win32_ComputerSystem
if ($cs.AutomaticManagedPagefile) {
    Set-CimInstance -InputObject $cs -Property @{ AutomaticManagedPagefile = $false }
}

# Set chinh xac PagingFiles (REG_MULTI_SZ) sang E:\pagefile.sys (Initial 8192 MB, Max 24576 MB)
Set-ItemProperty -Path $memKey -Name 'PagingFiles' -Type MultiString -Value @('E:\pagefile.sys 8192 24576')
Remove-ItemProperty -Path $memKey -Name 'ExistingPageFiles' -ErrorAction SilentlyContinue

$after = (Get-ItemProperty -Path $memKey -Name 'PagingFiles').PagingFiles
Write-Host ("Sau khi doi  : " + ($after -join ', ')) -ForegroundColor Green
Write-Host "`n[OK] Da chuyen pagefile sang o NVMe E: (nhanh hon 2.6x-3.4x)!" -ForegroundColor Green
Write-Host "Hay RESTART may de Windows ap dung E:\pagefile.sys va tra lai 20 GB tren o D:." -ForegroundColor Yellow
Write-Host "`nNhan phim bat ky de dong cua so..." -ForegroundColor Gray
$null = $Host.UI.RawUI.ReadKey("NoEcho,IncludeKeyDown")
