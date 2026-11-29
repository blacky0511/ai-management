# run-hidden.ps1 - 콘솔 창 없이 명령을 띄운다 (2026-11-24 16:30)
#
# 왜 필요한가: WMI Win32_Process.Create 로 "cmd.exe /c ..." 를 띄우면
# cmd.exe 가 **새 콘솔**을 받아 대표 화면에 Windows Terminal 창이 뜬다.
# 실측: 14:04:10.644 cmd.exe PID 168828 (부모 WmiPrvSE PID 78484) → 0.4초 뒤
# Terminal foreground. 그 cmd 는 총괄이 _gdiag3.py 를 돌린 것이었다.
#
# 부모 PowerShell 에 -WindowStyle Hidden 을 줘도, 자식 콘솔 앱은 콘솔을 새로 받는다.
# 자식도 Start-Process -WindowStyle Hidden 으로 띄워야 창이 안 생긴다.
param(
    [Parameter(Mandatory = $true)][string]$Command,
    [string]$WorkDir = (Get-Location).Path,
    [string]$LogPath = ''
)
$psi = @{
    FilePath         = 'cmd.exe'
    ArgumentList     = @('/c', $Command)
    WorkingDirectory = $WorkDir
    WindowStyle      = 'Hidden'
    PassThru         = $true
}
if ($LogPath) {
    $psi.RedirectStandardOutput = $LogPath
    $psi.RedirectStandardError  = $LogPath + '.err'
}
$p = Start-Process @psi
"started pid=$($p.Id) hidden=True"
