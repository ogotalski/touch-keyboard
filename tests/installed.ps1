# Общее для проверок установленной клавиатуры: msi.ps1 и self-update.ps1.
$ErrorActionPreference = 'Stop'
if (-not $env:CI) { throw 'Эта проверка ставит программу и сертификат: запускайте её только на сборочной машине.' }

Add-Type @'
using System; using System.Runtime.InteropServices;
public static class Win {
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string cls, string title);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr hwnd, uint message, IntPtr w, IntPtr l);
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

# Ждёт, пока клавиатура покажется.
function Get-Keyboard {
    foreach ($i in 1..50) {
        $hwnd = [Win]::FindWindow('TouchKeyboardWindow', [NullString]::Value)
        if ($hwnd -ne [IntPtr]::Zero -and [Win]::IsWindowVisible($hwnd)) { return $hwnd }
        Start-Sleep -Milliseconds 200
    }
    throw 'клавиатура не показалась'
}

function Start-Keyboard {
    Start-Process $shortcut
    Get-Keyboard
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

