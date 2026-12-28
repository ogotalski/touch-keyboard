# Ставит MSI, обновляет его при запущенной клавиатуре и удаляет.
# Меняет Program Files и доверенные сертификаты, поэтому только для сборочной машины:
#   pwsh tests/msi.ps1 -Msi старый.msi -Newer новый.msi -Thumbprint отпечаток
param([Parameter(Mandatory)]$Msi, [Parameter(Mandatory)]$Thumbprint, $Newer)
. "$PSScriptRoot/installed.ps1"
$trusted = "Cert:\LocalMachine\Root\$Thumbprint"

Assert (-not (Test-Path $exe) -and -not (Test-Path $trusted)) 'до установки ничего нет'

Invoke-Msi '/i' $Msi
Assert (Test-Path $shortcut) 'ярлык в «Пуске»'
Assert (Test-Path $trusted) 'сертификат доверенный'
foreach ($file in $exe, $Msi) { Assert ((Get-AuthenticodeSignature $file).Status -eq 'Valid') "подпись $file" }
Assert ((Get-Installed).Count -eq 1) 'одна запись в «Установленных приложениях»'

$hwnd = Start-Keyboard
Switch-Start $true
Assert (Test-OnTop $hwnd) 'открытый «Пуск» не закрывает клавиатуру'
Switch-Start $false

if ($Newer) {
    $old = (Get-FileHash $exe).Hash
    Invoke-Msi '/i' $Newer
    Assert (-not (Get-Process touch-keyboard -ErrorAction SilentlyContinue)) 'обновление закрыло старую клавиатуру'
    Assert ((Get-FileHash $exe).Hash -ne $old) 'обновление заменило программу'
    Assert ((Get-Installed).Count -eq 1) 'обновление не оставило вторую запись'
    Assert (Test-Path $trusted) 'после обновления сертификат на месте'
    [void](Start-Keyboard)
    $Msi = $Newer
}

Get-Process touch-keyboard | Stop-Process
Start-Sleep 1
Invoke-Msi '/x' $Msi
Assert (-not (Test-Path $exe) -and -not (Test-Path $shortcut)) 'после удаления нет ни программы, ни ярлыка'
Assert (-not (Test-Path $trusted)) 'после удаления сертификат больше не доверенный'
