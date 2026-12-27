# Собирает MSI из уже подписанного exe. Нужен WiX 3.14, на сборочных машинах GitHub он есть.
param([Parameter(Mandatory)]$Exe, [Parameter(Mandatory)]$Cer, [Parameter(Mandatory)]$Version, [Parameter(Mandatory)]$Out)
$ErrorActionPreference = 'Stop'

$work = Join-Path ([IO.Path]::GetTempPath()) ([Guid]::NewGuid())
New-Item $work -ItemType Directory | Out-Null

# Текст в установщике бывает только в RTF, а в нём кириллица — номерами букв.
$text = [IO.File]::ReadAllText("$PSScriptRoot/notice.txt") -replace "`r", ''
$body = -join ($text.ToCharArray() | ForEach-Object { if ($_ -eq "`n") { '\par ' } elseif ([int]$_ -lt 128) { $_ } else { "\u$([int]$_)?" } })
"{\rtf1\ansi{\fonttbl{\f0 Segoe UI;}}\f0\fs18 $body}" | Set-Content "$work/notice.rtf" -Encoding ascii

$extensions = '-ext', 'WixUIExtension', '-ext', 'WixIIsExtension'
$variables = "-dVersion=$Version", "-dExe=$(Resolve-Path $Exe)", "-dCer=$(Resolve-Path $Cer)", "-dNotice=$work\notice.rtf"
& "$env:WIX\bin\candle.exe" -nologo -arch x64 @extensions @variables -out "$work\msi.wixobj" "$PSScriptRoot\touch-keyboard.wxs"
if ($LASTEXITCODE) { throw 'candle' }
& "$env:WIX\bin\light.exe" -nologo -spdb -cultures:ru-RU -loc "$PSScriptRoot\ru-RU.wxl" @extensions -out $Out "$work\msi.wixobj"
if ($LASTEXITCODE) { throw 'light' }
Remove-Item $work -Recurse
