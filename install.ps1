# Starts SnipFix now and at every sign-in. To remove it: .\install.ps1 -Remove
param([switch]$Remove)
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
Get-Process SnipFix -ErrorAction SilentlyContinue | Stop-Process
if ($Remove) { Remove-ItemProperty $run SnipFix -ErrorAction SilentlyContinue; 'SnipFix removed'; exit }
Set-ItemProperty $run SnipFix "`"$PSScriptRoot\SnipFix.exe`""
Start-Process "$PSScriptRoot\SnipFix.exe"
"SnipFix runs: $((Get-ItemProperty $run).SnipFix)"
