# The test runner rewrites every storage command to a Test-* name before executing.
$ErrorActionPreference = 'Stop'
$script:released = $false
$script:registered = $false
$script:refreshed = $false
$script:id = '0000000000000001-0000000000000002'
function Test-Get-Service { @{Status='Running'} }
function Test-New-IscsiTargetPortal($TargetPortalAddress,$TargetPortalPortNumber) {
    if ($r.case -ne 'new' -or $TargetPortalAddress -ne $address -or $TargetPortalPortNumber -ne $port) { exit 63 }
    $script:created=$true
}
function Test-Get-IscsiTargetPortal {
    if ($r.case -ne 'new' -or $script:created) { @{TargetPortalAddress=$address;TargetPortalPortNumber=$port} }
}
function Test-Get-IscsiTarget {
    if ($r.action -eq 'discover' -and !$script:refreshed) { return }
    @{NodeAddress=$target;IsConnected=(!$script:released -and $r.action -ne 'discover')}
}
function Test-Update-IscsiTargetPortal($TargetPortalAddress,$TargetPortalPortNumber) {
    if ($TargetPortalAddress -ne $address -or $TargetPortalPortNumber -ne $port) { exit 60 }
    $script:refreshed=$true
}
function Test-Get-CimInstance($ClassName) {
    if ($ClassName -eq 'Win32_DiskDrive') { return @{SCSILogicalUnit=1} }
    $p = $port
    if ($r.case -eq 'sibling') { $p++ }
    @{TargetName=$target;PortalGroups=@(@{Portals=@(@{Address=$address;Port=$p})})}
}
function Test-Get-IscsiSession {
    if ($script:released -or $r.action -eq 'discover') { return }
    $session=@{TargetNodeAddress=$target;InitiatorNodeAddress=$r.client;IsConnected=$true;SessionIdentifier=$script:id;IsPersistent=$script:registered}
    $session
    if ($r.case -eq 'duplicate') { $session }
}
function Test-Get-IscsiConnection { @{TargetAddress=$address;TargetPortNumber=$port} }
function Test-Get-Disk {
    if ($script:released) { return }
    $value=$serial
    if ($r.case -eq 'wrong-disk') { $value='0000000000000000' }
    @{Number=42;BusType='iSCSI';Size=$r.size;SerialNumber=$value;IsOffline=($r.case -ne 'online');IsSystem=$false;IsBoot=$false;IsClustered=$false}
}
function Test-Register-IscsiSession($SessionIdentifier) {
    if ($SessionIdentifier -ne $script:id) { exit 61 }
    $script:registered=$true
}
function Test-Disconnect-IscsiTarget($NodeAddress,$SessionIdentifier) {
    if ($NodeAddress -ne $target -or $SessionIdentifier -ne $script:id -or $r.case -ne 'clean') { exit 62 }
    $script:released=$true
}
