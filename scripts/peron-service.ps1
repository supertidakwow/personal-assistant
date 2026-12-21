[CmdletBinding()]
param(
    [Parameter(Position=0)]
    [ValidateSet('install','status','start','stop','uninstall')]
    [string]$Action = 'status'
)
$ErrorActionPreference = 'Stop'
if ($env:OS -ne 'Windows_NT') { throw 'Installer ini memerlukan Windows.' }

$root = Split-Path -Parent $PSScriptRoot
$identity = [Security.Principal.WindowsIdentity]::GetCurrent()
$name = "Peron-Reminders-$($identity.User.Value)"
$folder = Join-Path $env:LOCALAPPDATA 'Peron'
$exe = Join-Path $folder 'peron-worker.exe'

function Get-PeronTask {
    Get-ScheduledTask -TaskPath '\' | Where-Object { $_.TaskName -eq $name }
}
function Stop-PeronTask {
    $task = Get-PeronTask
    if ($task.State -in 'Running','Queued') {
        Stop-ScheduledTask -InputObject $task
        for ($i=0; $i -lt 40; $i++) {
            Start-Sleep -Milliseconds 250
            if ((Get-PeronTask).State -notin 'Running','Queued') { return }
        }
        throw 'Proses Peron masih berjalan.'
    }
}
function Start-PeronTask {
    Start-ScheduledTask -TaskName $name -TaskPath '\'
    Start-Sleep -Seconds 2
    $task = Get-PeronTask
    if ($task.State -ne 'Running') {
        $info = Get-ScheduledTaskInfo -InputObject $task
        throw "Peron gagal berjalan. LastTaskResult=$($info.LastTaskResult). Periksa database dengan peron /list."
    }
    Write-Output "Peron aktif di $($task.Actions.WorkingDirectory)"
}

$current = Get-PeronTask
if ($current -and ($current.Actions.Execute -ne $exe)) {
    throw 'Nama tugas sudah digunakan program lain.'
}
if (!$current -and $Action -ne 'install') {
    if ($Action -in 'status','uninstall') { Write-Output 'Peron belum terpasang.'; return }
    throw 'Jalankan /background install terlebih dahulu.'
}
switch ($Action) {
    'install' {
        Push-Location -LiteralPath $root
        try {
            cargo build --locked --release --bin peron-worker
            if ($LASTEXITCODE -ne 0) { throw 'Build peron-worker gagal.' }
            $metadata = cargo metadata --locked --no-deps --format-version 1 | ConvertFrom-Json
            if ($LASTEXITCODE -ne 0) { throw 'Cargo metadata gagal.' }
            $binary = Join-Path $metadata.target_directory 'release\peron-worker.exe'
            $check = Start-Process -FilePath $binary -WorkingDirectory $root -ArgumentList '--check' -Wait -PassThru
            if ($check.ExitCode -ne 0) { throw 'Database tidak siap. Periksa dengan peron /list.' }
            $run = New-ScheduledTaskAction -Execute $exe -WorkingDirectory $root
            $login = New-ScheduledTaskTrigger -AtLogOn -User $identity.Name
            $user = New-ScheduledTaskPrincipal -UserId $identity.Name -LogonType Interactive -RunLevel Limited
            $settings = New-ScheduledTaskSettingsSet -ExecutionTimeLimit ([TimeSpan]::Zero) `
                -MultipleInstances IgnoreNew -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries `
                -RestartCount 3 -RestartInterval (New-TimeSpan -Minutes 1)
            New-Item -ItemType Directory -Path $folder -Force | Out-Null
            if ($current) { Stop-PeronTask }
            Copy-Item -LiteralPath $binary -Destination $exe -Force
            Register-ScheduledTask -TaskName $name -TaskPath '\' -Action $run -Trigger $login `
                -Principal $user -Settings $settings -Description 'Pengingat lokal Peron' -Force | Out-Null
            Start-PeronTask
        } finally {
            Pop-Location
        }
    }
    'start' { Start-PeronTask }
    'stop' { Stop-PeronTask; Write-Output 'Pengingat latar berhenti sampai login berikutnya atau /background start.' }
    'status' {
        Write-Output "Pengingat latar  $($current.State)"
        Write-Output "Folder proyek    $($current.Actions.WorkingDirectory)"
    }
    'uninstall' {
        Stop-PeronTask
        Unregister-ScheduledTask -InputObject $current -Confirm:$false
        if (Test-Path -LiteralPath $exe) { Remove-Item -LiteralPath $exe }
        Write-Output 'Tugas Peron dihapus. Database tetap tersimpan.'
    }
}
