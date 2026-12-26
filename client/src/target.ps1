# Compiled into the client. Only non-secret selectors cross this boundary, via stdin.
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$r = [Console]::In.ReadLine() | ConvertFrom-Json
$address = [string]$r.address
$port = [uint16]$r.port
$target = [string]$r.target
if ($target -cnotmatch '^iqn\.2026-01\.local\.tgtdock:[0-9a-f]{32}$' -or
    [ipaddress]::Parse($address).ToString() -cne $address -or $port -lt 1024) { exit 2 }
$serial = $target.Split(':')[-1].Substring(0,16)
if ((Get-Service -Name MSiSCSI).Status -ne 'Running') { exit 3 }
$portals = @(Get-IscsiTargetPortal | Where-Object {
    $_.TargetPortalAddress -eq $address -and $_.TargetPortalPortNumber -eq $port
})
if (!$portals.Count -and $r.action -eq 'discover') {
    New-IscsiTargetPortal -TargetPortalAddress $address -TargetPortalPortNumber $port | Out-Null
    $portals = @(Get-IscsiTargetPortal | Where-Object {
        $_.TargetPortalAddress -eq $address -and $_.TargetPortalPortNumber -eq $port
    })
}
if ($portals.Count -ne 1) { exit 2 }
function Find-ExactTarget {
    $match = @(Get-IscsiTarget -IscsiTargetPortal $portals[0] | Where-Object NodeAddress -ceq $target)
    if (!$match.Count) { return }
    $rows = @(Get-CimInstance -Namespace root/wmi -ClassName MSiSCSIInitiator_TargetClass | Where-Object TargetName -ceq $target)
    $endpoints = @($rows | ForEach-Object PortalGroups | ForEach-Object Portals)
    if ($match.Count -ne 1 -or $rows.Count -ne 1 -or $endpoints.Count -ne 1 -or
        $endpoints[0].Address -ne $address -or $endpoints[0].Port -ne $port -or
        $null -eq $match[0].IsConnected) { exit 2 }
    $match[0]
}
function Sessions {
    Get-IscsiSession | Where-Object TargetNodeAddress -ceq $target
}
$t = Find-ExactTarget
if ($r.action -eq 'discover') {
    if (!$t) {
        Update-IscsiTargetPortal -TargetPortalAddress $address -TargetPortalPortNumber $port | Out-Null
        $t = Find-ExactTarget
    }
    if (!$t -or $t.IsConnected -or @(Sessions).Count) { exit 2 }
    exit 0
}
if (!$t -or !$t.IsConnected) { exit 2 }
$s = @(Sessions)
if ($s.Count -ne 1 -or !$s[0].IsConnected -or $s[0].InitiatorNodeAddress -cne $r.client -or
    $s[0].SessionIdentifier -notmatch '^[0-9a-f]{16}-[0-9a-f]{16}$') { exit 2 }
$id = $s[0].SessionIdentifier
$c = @(Get-IscsiConnection -IscsiSession $s[0])
if ($c.Count -ne 1 -or $c[0].TargetPortNumber -ne $port) { exit 2 }
$remote = @($c[0].TargetAddress, $c[0].TargetNodeAddress | Where-Object { $_ } | Select-Object -Unique)
if ($remote.Count -ne 1 -or $remote[0] -ne $address) { exit 2 }
$d = @(Get-Disk -iSCSISession $s[0])
if ($d.Count -ne 1 -or $d[0].BusType -ne 'iSCSI' -or ([string]$d[0].SerialNumber).Trim() -cne $serial -or
    $null -eq $d[0].Number -or $null -eq $d[0].IsOffline -or $d[0].Size -ne $r.size -or
    $d[0].IsSystem -ne $false -or $d[0].IsBoot -ne $false -or $d[0].IsClustered -ne $false) { exit 2 }
$number = [uint32]$d[0].Number
$drive = @(Get-CimInstance -ClassName Win32_DiskDrive -Filter "Index=$number")
if ($drive.Count -ne 1 -or $drive[0].SCSILogicalUnit -ne 1) { exit 2 }
if ($r.action -eq 'register') {
    if ($r.session -cne $id) { exit 2 }
    Register-IscsiSession -SessionIdentifier $id | Out-Null
    $s = @(Sessions)
    if ($s.Count -ne 1 -or $s[0].SessionIdentifier -ne $id -or !$s[0].IsPersistent) { exit 2 }
}
if ($r.action -ne 'release') {
    @{ number=$number; offline=[bool]$d[0].IsOffline; persistent=[bool]$s[0].IsPersistent; session=$id } | ConvertTo-Json -Compress
    exit 0
}
# No online device can be released. Do not dismount, offline or force it here.
if ($r.session -cne $id -or $d[0].IsOffline -ne $true) { exit 4 }
Disconnect-IscsiTarget -NodeAddress $target -SessionIdentifier $id -Confirm:$false | Out-Null
for ($i=0; $i -lt 12; $i++) {
    $t = Find-ExactTarget
    $left = @(Get-Disk | Where-Object { $_.BusType -eq 'iSCSI' -and ([string]$_.SerialNumber).Trim() -ceq $serial })
    if ($t -and !$t.IsConnected -and !@(Sessions).Count -and !$left.Count) { exit 0 }
    Start-Sleep -Milliseconds 500
}
exit 2
