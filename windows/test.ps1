# Mocks only. No administrator rights or live iSCSI provider required.
$ErrorActionPreference = 'Stop'
$helper = Join-Path $PSScriptRoot 'TgtDock.ps1'
$params = @{ Portal='192.0.2.1:3260'; Target='iqn.2026-01.local.tgtdock:0123456789abcdef0123456789abcdef' }
$mock = @{ refresh=0; delay=0; visible=$false; connected=$false; session=$false; disk=$false }
$portalRow = [pscustomobject]@{TargetPortalAddress='192.0.2.1';TargetPortalPortNumber=3260}
$otherPortal = [pscustomobject]@{TargetPortalAddress='192.0.2.1';TargetPortalPortNumber=13260}
function Get-IscsiTargetPortal { $otherPortal; $portalRow; if ($mock.duplicate) { $portalRow } }
function Get-IscsiTarget($IscsiTargetPortal) {
    if ($IscsiTargetPortal -ne $portalRow) { throw 'Unscoped query' }
    [pscustomobject]@{NodeAddress='unrelated';IsConnected=$true}
    if ($mock.visible) { [pscustomobject]@{NodeAddress=$params.Target;IsConnected=$mock.connected} }
}
function Get-CimInstance($Namespace, $ClassName) {
    if ($Namespace -ne 'root/wmi' -or $ClassName -ne 'MSiSCSIInitiator_TargetClass') { throw 'Wrong provider' }
    if ($mock.providerError) { throw 'Provider unavailable' }
    $other = [pscustomobject]@{ Address=$otherPortal.TargetPortalAddress; Port=$otherPortal.TargetPortalPortNumber }
    [pscustomobject]@{ TargetName='unrelated'; PortalGroups=@([pscustomobject]@{ Portals=@($other) }) }
    if ($mock.missing) { return }
    $point = [pscustomobject]@{ Address=$portalRow.TargetPortalAddress; Port=$portalRow.TargetPortalPortNumber }
    if ($mock.wrongPort) { $point.Port=$otherPortal.TargetPortalPortNumber }
    if ($mock.wrongIp) { $point.Address='192.0.2.2' }
    $group = [pscustomobject]@{ Portals=@($point) }
    if ($mock.ambiguous) { $group.Portals += $other }
    [pscustomobject]@{ TargetName=$params.Target; PortalGroups=@($group) }
}
function Update-IscsiTargetPortal($TargetPortalAddress, $TargetPortalPortNumber) {
    if ($args.Count -or $TargetPortalAddress -ne $portalRow.TargetPortalAddress -or
        $TargetPortalPortNumber -ne $portalRow.TargetPortalPortNumber) { throw 'Wrong portal' }
    $mock.refresh++; $mock.visible = !$mock.absent
}
function Get-IscsiSession {
    if ($mock.denied) { throw 'Access denied' }
    if ($mock.session) { [pscustomobject]@{TargetNodeAddress=$params.Target} }
    [pscustomobject]@{TargetNodeAddress='unrelated'}
}
function Get-Disk {
    if ($mock.disk) { [pscustomobject]@{BusType='iSCSI';SerialNumber='   0123456789abcdef'} }
}
function Start-Sleep($Seconds) { $mock.delay++; if ($mock.release) { $mock.session=$false } }
function Expect-Failure($action, $message) {
    try { & $helper @params -Action $action | Out-Null } catch {
        if ($_.Exception.Message -like $message) { return }; throw
    }
    throw "Unexpected success: $action"
}
& $helper @params -Action Refresh | Out-Null
& $helper @params -Action Refresh | Out-Null
if ($mock.refresh -ne 1) { throw 'Refresh must be conditional' }
$portalRow, $otherPortal = $otherPortal, $portalRow
$params.Portal='192.0.2.1:13260'
$mock.visible=$false
& $helper @params -Action Refresh | Out-Null
if ($mock.refresh -ne 2) { throw 'Missing custom port refresh' }
# The Windows association can return a sibling port's IQN for both registrations.
foreach ($flag in 'wrongPort','wrongIp','missing','ambiguous') {
    $mock[$flag]=$true
    foreach ($action in 'Refresh','CheckLogout') { Expect-Failure $action 'Cannot verify*' }
    $mock[$flag]=$false
}
$mock.providerError=$true
Expect-Failure Refresh 'Provider unavailable'
$mock.providerError=$false
if ($mock.refresh -ne 2) { throw 'A portal mismatch is not a discovery miss' }
$mock.session=$true; $mock.release=$true
& $helper @params -Action CheckLogout | Out-Null
if ($mock.delay -ne 1) { throw 'Did not wait for session release' }
$mock.release=$false
foreach ($flag in 'connected','session','disk') {
    $mock[$flag]=$true
    Expect-Failure CheckLogout 'Windows still reports*'
    $mock[$flag]=$false
}
$mock.denied=$true
Expect-Failure CheckLogout 'Access denied'
$mock.visible=$false; $mock.absent=$true
Expect-Failure Refresh 'Cannot identify*'
$mock.duplicate=$true
Expect-Failure Refresh 'Expected one registered*'
if ($mock.refresh -ne 3) { throw 'Unexpected side effects' }
'PASS: exact portal and IQN, single refresh, logout, stale session, disk, query failure and ambiguity'
