# Mocks only. No administrator rights or live iSCSI provider required.
$ErrorActionPreference = 'Stop'
$helper = Join-Path $PSScriptRoot 'TgtDock.ps1'
$params = @{ Portal='192.0.2.1:3260'; Target='iqn.2026-01.local.tgtdock:0123456789abcdef0123456789abcdef' }
$mock = @{ refresh=0; delay=0; visible=$false; connected=$false; session=$false; disk=$false }
$portalRow = [pscustomobject]@{TargetPortalAddress='192.0.2.1';TargetPortalPortNumber=3260}
function Get-IscsiTargetPortal { $portalRow; if ($mock.duplicate) { $portalRow } }
function Get-IscsiTarget($IscsiTargetPortal) {
    if ($IscsiTargetPortal -ne $portalRow) { throw 'Unscoped query' }
    if ($mock.visible) { [pscustomobject]@{NodeAddress=$params.Target;IsConnected=$mock.connected} }
}
function Update-IscsiTargetPortal($InputObject) {
    if ($InputObject -ne $portalRow) { throw 'Wrong portal' }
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
if ($mock.refresh -ne 2) { throw 'Unexpected side effects' }
'PASS: scoped discovery, single refresh, logout, stale session, disk, query failure and ambiguity'
