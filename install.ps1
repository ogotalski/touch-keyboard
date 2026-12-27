#Requires -RunAsAdministrator
# Ставит клавиатуру в Program Files и доверяет её сертификату: только тогда Windows
# разрешит ей печатать в окна администратора.
#   powershell -ExecutionPolicy Bypass -File install.ps1 [-Uninstall]
param([switch]$Uninstall)
$ErrorActionPreference = 'Stop'

$dir = Join-Path $env:ProgramFiles 'TouchKeyboard'
$exe = Join-Path $dir 'touch-keyboard.exe'
$shortcut = Join-Path $env:ProgramData 'Microsoft\Windows\Start Menu\Programs\Touch Keyboard.lnk'
$cer = Join-Path $PSScriptRoot 'touch-keyboard.cer'
$thumbprint = (New-Object Security.Cryptography.X509Certificates.X509Certificate2 $cer).Thumbprint
$trusted = "Cert:\LocalMachine\Root\$thumbprint"

if (Get-Process touch-keyboard -ErrorAction SilentlyContinue) {
    throw 'Клавиатура запущена. Закройте её (меню значка в трее, Выход) и повторите.'
}

if ($Uninstall) {
    foreach ($path in $dir, $shortcut, $trusted) {
        if (Test-Path $path) { Remove-Item $path -Recurse }
    }
    'Клавиатура удалена, сертификат больше не доверенный.'
    return
}

Import-Certificate $cer -CertStoreLocation Cert:\LocalMachine\Root | Out-Null
$new = Join-Path $PSScriptRoot 'touch-keyboard.exe'
$signature = Get-AuthenticodeSignature $new
if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Thumbprint -ne $thumbprint) {
    Remove-Item $trusted
    throw "Подпись программы не сходится с сертификатом: $($signature.StatusMessage)"
}

New-Item $dir -ItemType Directory -Force | Out-Null
Copy-Item $new $exe -Force
Unblock-File $exe
$link = (New-Object -ComObject WScript.Shell).CreateShortcut($shortcut)
$link.TargetPath = $exe
$link.Save()
"Готово. Запустите Touch Keyboard из меню «Пуск». Отпечаток сертификата: $thumbprint"
