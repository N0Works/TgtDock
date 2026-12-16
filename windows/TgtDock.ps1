# Run in elevated PowerShell. Never changes login, persistence or timeout settings.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidateSet('Refresh','CheckLogout')][string]$Action,
    [Parameter(Mandatory)][ValidatePattern('^\d{1,3}(\.\d{1,3}){3}:\d{1,5}$')][string]$Portal,
    [Parameter(Mandatory)][ValidatePattern('^iqn\.2026-01\.local\.tgtdock:[a-f0-9]{32}$')][string]$Target
)
$ErrorActionPreference = 'Stop'
$address, $port = $Portal.Split(':')
if ([ipaddress]::Parse($address).ToString() -ne $address -or [int]$port -lt 1024 -or [int]$port -gt 65535) {
    throw 'Expected a canonical IPv4 address and port 1024-65535.'
}
$registered = @(Get-IscsiTargetPortal | Where-Object {
    $_.TargetPortalAddress -eq $address -and $_.TargetPortalPortNumber -eq [int]$port
})
if ($registered.Count -ne 1) { throw 'Expected one registered portal. Check Discovery and the initiator address.' }
function Find-Target {
    $found = @(Get-IscsiTarget -IscsiTargetPortal $registered[0] | Where-Object NodeAddress -eq $Target)
    if (!$found.Count) { return }

    # Windows can return the same IQNs for every port on one IP. Check the target's own endpoint.
    $rows = @(Get-CimInstance -Namespace root/wmi -ClassName MSiSCSIInitiator_TargetClass |
        Where-Object TargetName -eq $Target)
    $endpoints = @($rows | ForEach-Object PortalGroups | ForEach-Object Portals)
    if ($rows.Count -ne 1 -or $endpoints.Count -ne 1 -or
        $endpoints[0].Address -ne $address -or $endpoints[0].Port -ne [int]$port) {
        throw 'Cannot verify one portal for this IQN. Check the address, port and target in TgtDock.'
    }
    $found
}
$match = @(Find-Target)
if ($Action -eq 'Refresh' -and !$match.Count) {
    # The portal CIM key is the address alone; another port can share that IP.
    Update-IscsiTargetPortal -TargetPortalAddress $address -TargetPortalPortNumber ([uint16]$port) | Out-Null
    $match = @(Find-Target)
}
if ($match.Count -ne 1) { throw 'Cannot identify one target on this portal. Check the IQN, publication and access policy.' }
if ($Action -eq 'Refresh') {
    $match[0] | Select-Object NodeAddress, IsConnected
    return
}

# A successful disconnect request alone does not prove the session is gone.
$serial = $Target.Split(':')[-1].Substring(0, 16)
for ($attempt = 0; $attempt -lt 16; $attempt++) {
    $sessions = @(Get-IscsiSession | Where-Object TargetNodeAddress -eq $Target)
    $disks = @(Get-Disk | Where-Object { $_.BusType -eq 'iSCSI' -and ([string]$_.SerialNumber).Trim() -eq $serial })
    $match = @(Find-Target)
    if ($match.Count -ne 1 -or $null -eq $match[0].IsConnected) { throw 'Target status unknown. Do not stop TgtDock.' }
    if (!$sessions.Count -and !$disks.Count -and !$match[0].IsConnected) {
        'Windows has released the disk. Confirm no session in TgtDock before maintenance.'
        return
    }
    if ($attempt -lt 15) { Start-Sleep -Seconds 1 }
}
throw 'Windows still reports the disk or session. Close files, check persistent login and disconnect in iSCSI Initiator. Do not force removal.'
