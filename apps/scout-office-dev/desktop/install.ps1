param([Parameter(Mandatory)][string]$Release)
$ErrorActionPreference = 'Stop'
$package = (Resolve-Path -LiteralPath $Release).Path
$reader = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../village_reader.py')).Path
$python = py -3.12 -c "import sys; print(sys.executable)"
if ($LASTEXITCODE -ne 0 -or !(Test-Path -LiteralPath $python)) { throw 'Python 3.12 is required.' }
$destination = Join-Path $env:LOCALAPPDATA 'ScoutOffice/Desktop'
dotnet publish (Join-Path $PSScriptRoot 'ScoutOffice.csproj') -c Release -r win-x64 --no-self-contained -o $destination --nologo
if ($LASTEXITCODE -ne 0) { throw 'Desktop build failed.' }
$settings = [ordered]@{Python=$python; Reader=$reader; Release=$package} | ConvertTo-Json
[IO.File]::WriteAllText((Join-Path $destination 'office.json'), $settings, [Text.UTF8Encoding]::new($false))
$desktop = [Environment]::GetFolderPath('DesktopDirectory')
$shell = New-Object -ComObject WScript.Shell
$shortcut = $shell.CreateShortcut((Join-Path $desktop '조사병단 마을 (로컬).lnk'))
$shortcut.TargetPath = Join-Path $destination 'ScoutOffice.exe'
$shortcut.Arguments = ''
$shortcut.WorkingDirectory = $destination
$shortcut.IconLocation = $shortcut.TargetPath + ',0'
$shortcut.Description = '조사병단 지휘소'
$shortcut.WindowStyle = 1
$shortcut.Save()
