' hidden-launch.vbs - launch a PowerShell script with no console at all (2026-11-24)
'
' Why: when a scheduled task runs powershell.exe directly, Task Scheduler allocates a
' console even if -WindowStyle Hidden is passed, so a window appeared.
' Measured 16:29: KukbisilAgent LastRun 16:29:22 -> Terminal foreground 16:29:22.246
'                 HQ-Relay-Inbox LastRun 16:29:30 -> Terminal foreground 16:29:31.067
' Both tasks already had -WindowStyle Hidden.
'
' wscript.exe is a GUI subsystem host, so it never creates a console. Launching
' PowerShell from it with window style 0 keeps the window from ever appearing.
'
' Usage: wscript.exe //nologo hidden-launch.vbs "<path to .ps1>"
Option Explicit
Dim sh, target, cmd
If WScript.Arguments.Count < 1 Then WScript.Quit 1
target = WScript.Arguments(0)
Set sh = CreateObject("WScript.Shell")
cmd = "powershell.exe -NoProfile -ExecutionPolicy Bypass -File """ & target & """"
sh.Run cmd, 0, False
