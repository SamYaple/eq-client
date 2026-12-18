# install-task.ps1: registers (or re-registers) the per-user scheduled task that runs nightly.ps1.
# Runs only while this user is logged on (no stored password, no admin), daily at 03:00 local time;
# a run missed while the PC was off starts when it is next on. Remove with:
#   Unregister-ScheduledTask -TaskName 'eq-client nightly' -Confirm:$false
$here = $PSScriptRoot
$action = New-ScheduledTaskAction -Execute 'powershell.exe' `
    -Argument "-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File `"$here\nightly.ps1`"" `
    -WorkingDirectory $here
$trigger = New-ScheduledTaskTrigger -Daily -At '03:00'
$settings = New-ScheduledTaskSettingsSet -StartWhenAvailable -MultipleInstances IgnoreNew `
    -ExecutionTimeLimit (New-TimeSpan -Hours 4) -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries
Register-ScheduledTask -TaskName 'eq-client nightly' -Action $action -Trigger $trigger -Settings $settings `
    -Description 'eq-client main: CI Windows checks, frame-time and memory bench, one report .' -Force |
    Select-Object TaskName, State
