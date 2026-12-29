# Portable Windows client TASK

## Document maintenance rules

- Maintain current progress and next steps only, not a journal. Replace stale blockers instead of appending history.
- Keep implementation detail, logs, review and approval history elsewhere. Link to evidence and the [spec](../spec.md#optional-windows-desktop-preview). Do not change scope without confirmation.

## Progress rules

- Check each subtask immediately after implementation and verification. Check a TASK only after all its items and acceptance criteria pass. Keep earlier automated tests passing; resolve spec conflicts first.

## TASK 1. Independent desktop access

- [x] **TASK 1 complete**
- [x] **1.1** Separate desktop login, expiry, permissions and logout from web access.
- [x] **1.A** Tests cover cookie isolation, expiration and denied operations.

## TASK 2. Windows portable preview

- [ ] **TASK 2 complete**
- [x] **2.1** Build a Korean/English GPUI portable app with certificate verification and dashboard access.
- [x] **2.2** Check create, publish, CHAP, scoped connection, boot option and safe release using synthetic cases.
- [ ] **2.A** Demonstrate login, connection, reconnect, device identification and safe release in a separately approved disposable environment.

## TASK 3. Windows expansion and distribution

- [ ] **TASK 3 complete**
- [x] **3.1** Verify offline RAW and offline, waiting and connected split growth eligibility, total size confirmation and postcondition checks using fixtures.
- [x] **3.2** Build Windows x64 portable and per-user NSIS packages.
- [x] **3.3** Wire the login links and checked package bundle into the Docker release workflow.
- [ ] **3.A** Verify artifacts and login downloads in an isolated runtime image; verify install and uninstall only on a disposable Windows system.

## TASK 4. Windows startup and local discovery

- [x] **4.1** Embed the multi-size application icon, require elevation and package the same executable with Korean and English setup, uninstall and an optional desktop shortcut.
- [x] **4.2** Add management-interface mDNS advertisement, automatic search, explicit selection and registered portal hints. Preserve manual login and pin verification.
- [ ] **4.A** Run the [Windows launch and LAN discovery checks](../validation.md#windows-launch-and-lan-discovery) on disposable Windows and Docker hosts.

## Resume

The redesigned client has synthetic GPUI coverage for Korean and English at default and minimum window sizes. Include keyboard navigation, high DPI, installer language inheritance and saved language selection in the disposable Windows checks. Synthetic renders do not close the live acceptance items.

2.A, 3.A and 4.A need a disposable Windows VM and isolated Docker engine. No live iSCSI operations, installed disk changes or deployment. Linux desktop is out of scope.
