# Установленная клавиатура сама ставит последний релиз с GitHub, когда касаются уведомления о нём.
# Только для сборочной машины, как и msi.ps1. Все программы должны быть собраны с версией старше релиза:
#   pwsh tests/self-update.ps1 -Msi старый.msi -Script папка-с-install.ps1 -Refused новее-релиза.msi
param([Parameter(Mandatory)]$Msi, [Parameter(Mandatory)]$Script, [Parameter(Mandatory)]$Refused)
. "$PSScriptRoot/installed.ps1"
$thumbprint = [Security.Cryptography.X509Certificates.X509Certificate2]::new("$PSScriptRoot/../touch-keyboard.cer").Thumbprint
$downloaded = "$env:TEMP\touch-keyboard-setup.msi"

# Касается уведомления, пока клавиатура не закроется: про новую версию она узнаёт не сразу.
function Invoke-Update {
    $hwnd = Start-Keyboard
    $running = Get-Process touch-keyboard
    foreach ($i in 1..60) {
        [void][Win]::PostMessage($hwnd, 0x8003, [IntPtr]1, [IntPtr]0x405) # WM_TRAY, NIN_BALLOONUSERCLICK
        if ($running.WaitForExit(1000)) { return }
    }
    throw 'клавиатура не стала обновляться'
}

function Wait-Keyboard {
    foreach ($i in 1..60) {
        if (Get-Process touch-keyboard -ErrorAction SilentlyContinue) { return Get-Keyboard }
        Start-Sleep 1
    }
    throw 'клавиатура не открылась снова'
}

function Uninstall-Keyboard {
    Get-Process touch-keyboard | Stop-Process
    Start-Sleep 1
    $p = Start-Process msiexec -ArgumentList '/x', (Get-Installed)[0].PSChildName, '/qn', '/norestart' -Wait -PassThru
    Assert ($p.ExitCode -eq 0 -and -not (Test-Path $exe) -and -not (Test-Path $shortcut)) 'удалилась целиком'
}

foreach ($way in 'MSI', 'install.ps1') {
    "== стояла из $way"
    if ($way -eq 'MSI') { Invoke-Msi '/i' $Msi } else { powershell -ExecutionPolicy Bypass -File "$Script/install.ps1" }
    $old = (Get-AuthenticodeSignature $exe).SignerCertificate.Thumbprint
    Assert ($old -ne $thumbprint) 'до обновления стоит не релиз'
    Invoke-Update
    $hwnd = Wait-Keyboard
    $signature = Get-AuthenticodeSignature $exe
    Assert ($signature.Status -eq 'Valid' -and $signature.SignerCertificate.Thumbprint -eq $thumbprint) 'теперь стоит подписанный релиз'
    Assert ((Get-Process touch-keyboard).Path -eq $exe) 'запущена одна клавиатура, установленная'
    Assert ((Get-Installed).Count -eq 1) 'одна запись в «Установленных приложениях»'
    Assert (-not (Test-Path $downloaded)) 'скачанный установщик убран'
    Switch-Start $true
    Assert (Test-OnTop $hwnd) 'открытый «Пуск» не закрывает клавиатуру'
    Switch-Start $false
    Uninstall-Keyboard
}

'== установщик отказался'
Invoke-Msi '/i' $Refused
$old = (Get-FileHash $exe).Hash
Invoke-Update
# Он объясняет почему и ждёт ответа. Нажатие дойдёт, только если его окно впереди.
Start-Sleep 10
Assert (-not (Get-Process touch-keyboard -ErrorAction SilentlyContinue)) 'клавиатура ждёт установщика'
foreach ($flags in 0, 2) { [Win]::keybd_event(0x0D, 0, $flags, [IntPtr]::Zero) }
[void](Wait-Keyboard)
Assert ((Get-FileHash $exe).Hash -eq $old) 'открылась прежняя клавиатура'
Assert (-not (Test-Path $downloaded)) 'скачанный установщик убран'
Uninstall-Keyboard
