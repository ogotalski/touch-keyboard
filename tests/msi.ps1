# Ставит MSI, обновляет его при запущенной клавиатуре и удаляет.
# Меняет Program Files и доверенные сертификаты, поэтому только для сборочной машины:
#   pwsh tests/msi.ps1 -Msi старый.msi -Newer новый.msi -Thumbprint отпечаток
param([Parameter(Mandatory)]$Msi, [Parameter(Mandatory)]$Thumbprint, $Newer)
$ErrorActionPreference = 'Stop'
if (-not $env:CI) { throw 'Эта проверка ставит программу и сертификат: запускайте её только на сборочной машине.' }

Add-Type @'
using System; using System.Runtime.InteropServices;
public static class Win {
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string cls, string title);
    [DllImport("user32.dll")] public static extern bool GetWindowBand(IntPtr hwnd, out uint band);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hwnd);
}
'@

$exe = "$env:ProgramFiles\TouchKeyboard\touch-keyboard.exe"
$shortcut = "$env:ProgramData\Microsoft\Windows\Start Menu\Programs\Touch Keyboard.lnk"
$trusted = "Cert:\LocalMachine\Root\$Thumbprint"

function Assert($ok, $what) {
    if (-not $ok) { throw "НЕ ТАК: $what" }
    "ok: $what"
}

function Invoke-Msi($action, $path) {
    $log = "$env:TEMP\touch-keyboard-msi.log"
    $p = Start-Process msiexec -ArgumentList $action, "`"$(Resolve-Path $path)`"", '/qn', '/norestart', '/l*v', "`"$log`"" -Wait -PassThru
    if ($p.ExitCode) {
        Get-Content $log | Select-String 'Return value 3|Error \d+|CAQuietExec|AddMachineCertificate|RESTART MANAGER' | Select-Object -Last 40
        throw "msiexec $action $path вернул $($p.ExitCode)"
    }
}

function Get-Installed {
    @(Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*' | Where-Object InstallLocation -like '*TouchKeyboard*')
}

function Start-Keyboard {
    Start-Process $exe -ArgumentList '--show'
    foreach ($i in 1..50) {
        $hwnd = [Win]::FindWindow('TouchKeyboardWindow', [NullString]::Value)
        if ($hwnd -ne [IntPtr]::Zero -and [Win]::IsWindowVisible($hwnd)) { return $hwnd }
        Start-Sleep -Milliseconds 200
    }
    throw 'клавиатура не показалась'
}

Assert (-not (Test-Path $exe) -and -not (Test-Path $trusted)) 'до установки ничего нет'

Invoke-Msi '/i' $Msi
Assert (Test-Path $shortcut) 'ярлык в «Пуске»'
Assert (Test-Path $trusted) 'сертификат доверенный'
foreach ($file in $exe, $Msi) { Assert ((Get-AuthenticodeSignature $file).Status -eq 'Valid') "подпись $file" }
Assert ((Get-Installed).Count -eq 1) 'одна запись в «Установленных приложениях»'

$hwnd = Start-Keyboard
$band = 0
[void][Win]::GetWindowBand($hwnd, [ref]$band)
Assert ($band -eq 2) "окно в слое uiAccess, выше «Пуска» (слой $band)"

if ($Newer) {
    Invoke-Msi '/i' $Newer
    Assert (-not (Get-Process touch-keyboard -ErrorAction SilentlyContinue)) 'обновление закрыло старую клавиатуру'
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
