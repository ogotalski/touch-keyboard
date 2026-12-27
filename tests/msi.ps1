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
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hwnd, out Rect r);
    [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(Point p);
    [DllImport("user32.dll")] public static extern void keybd_event(byte key, byte scan, uint flags, IntPtr extra);
    public struct Rect { public int Left, Top, Right, Bottom; }
    public struct Point { public int X, Y; }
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
    Start-Process $shortcut
    foreach ($i in 1..50) {
        $hwnd = [Win]::FindWindow('TouchKeyboardWindow', [NullString]::Value)
        if ($hwnd -ne [IntPtr]::Zero -and [Win]::IsWindowVisible($hwnd)) { return $hwnd }
        Start-Sleep -Milliseconds 200
    }
    throw 'клавиатура не показалась'
}

function Switch-Start($open) {
    $before = [Win]::GetForegroundWindow()
    [Win]::keybd_event(0x5B, 0, 0, [IntPtr]::Zero)
    [Win]::keybd_event(0x5B, 0, 2, [IntPtr]::Zero)
    Start-Sleep 2
    if ($open -and [Win]::GetForegroundWindow() -eq $before) { throw '«Пуск» не открылся' }
}

# Углы, а не середина: обычную клавиатуру при открытом «Пуске» снизу закрывает панель задач.
function Test-OnTop($hwnd) {
    $r = New-Object Win+Rect
    [void][Win]::GetWindowRect($hwnd, [ref]$r)
    foreach ($x in ($r.Left + 9), ($r.Right - 9)) {
        foreach ($y in ($r.Top + 9), ($r.Bottom - 9)) {
            if ([Win]::WindowFromPoint([Win+Point]@{ X = $x; Y = $y }) -ne $hwnd) { return $false }
        }
    }
    $true
}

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
