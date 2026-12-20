# Local Hyper-V only. Environment variables carry data, never PowerShell code.
$ErrorActionPreference = 'Stop'
# The desktop matches "Hyper-V is not enabled" to offer its setup steps.
if (-not (Get-Module -ListAvailable Hyper-V)) { throw 'Hyper-V is not enabled. Turn on the Hyper-V Windows feature, then restart.' }
Import-Module Hyper-V -ErrorAction Stop
try { $null = Get-VMHost -ErrorAction Stop } catch {
    # A standard (non-elevated) session needs group membership. The desktop matches this text.
    if ("$_" -match 'required permission') { throw 'Hyper-V needs permission for this account. Add it to the Hyper-V Administrators group, then sign out and back in.' }
    throw
}
if ((Get-Service vmms).Status -ne 'Running') { throw 'Start the Hyper-V management service.' }
if ($env:BOXCRAFT_ACTION -eq 'probe') { return }
if ($env:BOXCRAFT_ACTION -notin 'check','live') { throw 'Unknown BoxCraft operation.' }

$name = 'BoxCraft-' + [guid]::NewGuid().ToString('N')
$machine = $null
try {
    $live = $env:BOXCRAFT_ACTION -eq 'live'
    $bytes = if ($live) { [int64]$env:BOXCRAFT_MIB * 1MB } else { 512MB }
    $legacy = $live -and $env:BOXCRAFT_FIRMWARE -eq 'BIOS'
    $generation = if ($legacy) { 1 } else { 2 }
    $machine = New-VM -Name $name -Generation $generation -NoVHD -MemoryStartupBytes $bytes
    if (-not $live) { return }
    Set-VM -VM $machine -AutomaticStartAction Nothing -AutomaticStopAction TurnOff -AutomaticCheckpointsEnabled $false -CheckpointType Disabled
    $machine | Get-VMNetworkAdapter | Remove-VMNetworkAdapter
    Set-VMProcessor -VM $machine -Count ([int]$env:BOXCRAFT_CPUS)
    if ($legacy) {
        $dvd = Get-VMDvdDrive -VM $machine | Select-Object -First 1
        if ($dvd) { Set-VMDvdDrive -VMDvdDrive $dvd -Path $env:BOXCRAFT_ISO }
        else { Add-VMDvdDrive -VM $machine -Path $env:BOXCRAFT_ISO }
        Set-VMBios -VM $machine -StartupOrder @('CD','IDE','LegacyNetworkAdapter','Floppy')
    } else {
        $dvd = Add-VMDvdDrive -VM $machine -Path $env:BOXCRAFT_ISO -Passthru
        Set-VMFirmware -VM $machine -FirstBootDevice $dvd -EnableSecureBoot Off
    }
    Start-VM -VM $machine | Out-Null
    $console = Start-Process -FilePath "$env:SystemRoot\System32\vmconnect.exe" -ArgumentList @('localhost',$name) -PassThru
    while (-not $console.WaitForExit(1000)) {
        if ((Get-VM -Id $machine.Id).State -eq 'Off') { break }
    }
} finally {
    # Only the VM returned from this invocation of New-VM can be removed.
    if ($null -ne $machine) {
        $owned = Get-VM -Id $machine.Id
        if ($owned.State -ne 'Off') { Stop-VM -VM $owned -TurnOff -Force -Confirm:$false }
        Remove-VM -VM $owned -Force -Confirm:$false
    }
}
