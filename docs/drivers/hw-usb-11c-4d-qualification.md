# HW-USB-11C-4D — Observation-only desktop access

2026-12-15. Existing candidate, milestone 2 only. Logs under
`target/hw-usb-11c-4d-FoZjZg/`. Retain the [4C qualification](hw-usb-11c-4c-qualification.md),
[4C-1 decisions](hw-usb-11c-4c-1-architecture-decisions.md), 4A libc copy
correction, incomplete full libc run and all historical failures and retired images.

| Gate | Status | Evidence and limits |
|---|---|---|
| ARCHITECTURE-DECISIONS | PASS | Owner approved authenticated application instance plus live Account session, UAC mediation, sessiond eligibility, VFS enforcement, one attachment without persistence or inheritance, and fencing new work while accepted work settles. Design approval only. |
| VFS-ACCESS-STATUS-QUERY | PASS | Optional v1 absolute target or named leaf's parent. Authenticated caller, UID/GID, registration and root checks; caller traversal and topology revision checked under VFS lock. No private path disclosure on lookup failure. |
| CLIENT-INTEGRATION | PASS | libc volume_access::query checks returned length, version, nonzero echoed ID and consistent state. Old peers, errors and replay yield None. |
| FILES-PERMISSION-PRESENTATION | PASS | Poll and focus refresh; compare epoch and publication with inventory. Device details and /mnt status distinguish read-only, writable without app grant, protected, quarantined and unavailable. Dim and refuse cut, paste, folder and text creation, including keyboard paths. Ordinary outbound copy remains available. |
| OBSERVATION-ONLY-CONTRACT | PASS | No delegated operations implemented: supported, requestable and effective delegation masks zero. Nonzero masks fail closed. No grant table, consent action, raw access, persistence, admission change, formatting backend or mutation probe. |
| EXISTING-EROFS-ENFORCEMENT | PASS | Hosted VFS authorize_write checks for root and ordinary create/mkdir before and after observation still return ReadOnlyFilesystem. Preserve historic native EROFS (30). Mode-only existing opens remain unqualified. |
| ATTACHMENT-LIFECYCLE | PASS | Hosted FAT publication, observation by multiple UIDs, unchanged mutation counter, withdrawal, absence and new incarnation; private rejection and quarantine. Stale VFS view and Files epoch mismatch tested. App exec and session changes use the hosted contract model only. |
| LOCALIZATION-AND-THEMES | PASS | Hosted native Canvas renders English and right-aligned Persian permission text in light and dark themes. Existing cancel-only format dialog and Escape tests retained. |
| HOSTED-REGRESSIONS | PARTIAL | One historical VFS failure; results below. |
| NATIVE-QUALIFICATION | NOT_RUN | No guest desktop, physical device, latency, live session transition or USB matrix run. Build checks only. |
| MILESTONE-3-READINESS | PARTIAL | Ready for negative enforcement review. Complete mediation, trusted instance/session join, revoke/use races and settlement evidence remain outstanding. No issuance authorized. |

StorageCtl selector 11 uses the existing three arguments (operation, input
length, in/out buffer of at least max(input length, 72)). The copied file
channel preserves its existing frame size: opcode 34, token = observation ID,
arg0 = selector, arg1 = version, path in payload. The correlated reply retains
the operation and uses result0 = 35, result1 = observation ID on success.
Inventory and RPC VERSION remain unchanged. Restricted with unknown mode means
protected; restricted with writable mode means no delegated write grant.
Read-only describes the enforced binding, not proof of a hardware switch.
A closed or inaccessible lookup can fail as unavailable. No inference about
all existing-file access or active interactive membership is possible.

Hosted x86_64-unknown-linux-gnu: IPC 186 PASS, FS 145 PASS, SM 6 PASS,
Files native-svg 35 PASS / 1 ignored, UI 278 default and 279 svg PASS,
libc file_ops 9 and volume_access 1 PASS. VFS 106 PASS;
boot_root_seed_precedes_registration_and_writable_service_publication FAIL
again (file_channel.rs:111). Initial IPC negative test incorrectly treated
protected mode zero as malformed; retained in libs, corrected to contradictory
read-only mode and rerun. Both audit_vfs_cutover.py --check and --no-growth
PASS. Gated VFS cargo check PASS with vfs-c1e2-test,vfs-c2e-candidate and
SUNLIGHT_USB_VFS_READ, PREFLIGHT and WRITABLE_FAT settings enabled.
Ordinary `cargo build --offline -p sunlight-kernel` restored and verified
PASS, exit 0 (ordinary-final, 1m 23s).

Desktop mutations: **BLOCKED**. Reboot persistence: **BLOCKED**.
Physical writable readiness: **BLOCKED**. Production writable readiness: **BLOCKED**.

## HW-USB-11C-4D-1 — native follow-up, 2026-12-15

This supersedes the native and readiness rows above. Evidence under
`target/4d1-Q3dg/`: Q35, two vCPUs, USB keyboard and mouse, separate
64 MiB copies of the 11B-2B-3B-3 sea-read-2cpu.before.img seed.
SeaBIOS/OVMF read-only: sea/ovmf (read.iso); writable profile:
seaw, sea2/ovmfw (fixed.iso). Each directory retains command.json,
serial.log, trace and native frames. The contender is a profile fixture,
not a Files permission. No change to issuance, admission or enforcement.

| Gate | Result | Evidence |
|---|---|---|
| NATIVE-ACCESS-STATUS | PARTIAL | SeaBIOS sea/253.ppm and 499.ppm show persistent Mounted in /mnt. Opening the volume now clears the old notification so draw_status can display access. Both corrected writable guests show the label. Corrected read-only automatic label NOT_RUN. |
| MEDIA-CAPABILITY-DISTINCTION | PASS | Both firmware paths: sea/read.png and ovmf/access.png show Read-only volume in device details; seaw/access.png and ovmfw/access.png show Writable volume · No app write grant. Writable receipts in sea2 and ovmfw. |
| ATTACHMENT-STATUS-LIFECYCLE | PASS | SeaBIOS read-only source 1 connection 3 → None, Home and unavailable (sea/removed.png) → source 2 connection 4 unmounted (sea/reconnected.png). Explicit remount changed publication 9223372041149743107 → 9223372041149743115; sea/943.ppm still read-only. OVMF reconnect NOT_RUN. |
| FILES-RESTART | PASS | sea2: PID 41 reaped; 47 and then 49 independently rediscovered the same mounted publication. English sea2/restart.png shows no app write grant. No restoration of permission observed. |
| LOCALIZATION-AND-THEMES | FAIL | English dark PASS. LANG=fa sunlight-files /mnt selected Persian but displayed question marks (sea2/persian.png), including the status. Light NOT_RUN: Files calls window.run, which fixes sunlight_dark in sunlight-ui/app.rs:946. Hosted Canvas results do not qualify either native case. |
| EXISTING-EROFS-ENFORCEMENT | PARTIAL | OVMF Ctrl+Shift+N and Ctrl+V left the view unchanged (ovmfw/negative.png); no positive clipboard control. Disabled UI is not a fresh errno test. Native errno 30 evidence remains historical 4A; new direct probe NOT_RUN. No observed grant or mutation; zero-mask contract evidence above. |
| RESOURCE-SETTLEMENT | PASS | sea, ovmf, sea2 and ovmfw show normal Files unmount, shutdown.json status 0, VFS settlement and S5. Both completed writable runs show authenticated receipt and withdrawal. Initial seaw FAIL: driver timeout, launcher exit 143, no settlement claimed; retired, never reused. |
| INDEPENDENT-IMAGE-AUDIT | PASS | All five offline fsck.fat -vn reports clean (3 files, 18/129022 clusters); every image matches seed SHA-256 460f03f404a569e2dc1a125253690d73797a5141ae5101aa2240d0152792570b. This does not settle seaw. |
| MILESTONE-2-QUALIFICATION | PARTIAL | Native Persian failure, light coverage and corrected read-only replay outstanding. |
| MILESTONE-3-READINESS | BLOCKED | No progression or runtime issuance. |

Retain initial cursor/launch timing failures and premature contender assertions:
no Files mount hit on first post-TTY click; subsequent UI clicks reached Files.
Ordinary `cargo build --offline -p sunlight-kernel` restored, PASS (ordinary,
exit 0, 4m44s). Full matrix NOT_RUN. Desktop mutations, reboot persistence,
physical writable readiness and production writable readiness remain **BLOCKED**.

## HW-USB-11C-4D-2 — observation only, 2026-12-15

Evidence: `target/4d2/`. Q35, two vCPUs, USB keyboard/mouse. Each boot
used its own 64 MiB copy of the 11B-2B-3B-3 SeaBIOS read seed. First
pair sea/ovmf (read.iso); final sea2/ovmf2 (rtl.iso). Full frames in each
final directory: en-dark.png, en-light.png, fa-dark.png, fa-light.png
(use ovmf2/confirmed.png for the final settled Persian light frame).
See qualified.png for the contact sheet. Earlier captures, raw numbered
frames, launcher logs and 4D-1 evidence remain historical evidence.

| Gate | Status | Evidence |
|---|---|---|
| PERSIAN-RENDERING-ROOT-CAUSE | PASS | Before production edits, repro failed: the Persian pixels exactly matched literal question marks with spaces preserved. UiSmall via sf_right reaches sun-font/src/lib.rs:416: after primary and emoji misses, ResolvedFont::Missing uses the question-mark glyph. Right alignment alone cannot shape Arabic script. |
| UTF8-PRESERVATION | PASS | VFS reports numeric state, not translated text. Media::permission selects a static UTF-8 str locally. The exact Persian source assertion passed before the pixel failure. Notifications copy bytes and decode with from_utf8; tested labels fit the buffer. No recoding fix needed. |
| PERSIAN-NATIVE-RENDERING | PASS | Files reuses Clipman's rich-label SizedFont, Inter and Noto Naskh Arabic, cached lazily for Persian labels. Both final guests show درایو فقط خواندنی است with joined letters. No shared renderer change. |
| RTL-LAYOUT | PASS | Permission, heading and actions right aligned. First pair exposed a trailing slash in the mixed path; a left-to-right mark before /mnt fixes it in both final guests. Scope: removable labels, not a mirrored desktop. |
| LIGHT-AND-DARK-THEMES | PASS | Both languages on both firmware paths. SUNLIGHT_THEME=light selects run_with; ordinary run remains dark. Initial dropped or malformed TTY input and early captures do not count as successful launches. |
| NATIVE-ACCESS-STATUS | PASS | Both final serial logs show source 1, None → publication 9223372041149743107 → None. Opening /mnt and independent Files launches show read-only. Retain 4D-1 writable/no-grant, reconnect and restart evidence; fresh writable and reconnect replay NOT_RUN. |
| EROFS-ENFORCEMENT | PASS | After observation, mkdir /mnt/denied returned VFS errno 30 and shell exit 1 on both final guests. OVMF initial mistyped command excluded; see denial2.png. sea2/menu2.png shows dim Cut/Paste and available Copy. Hosted Files covers both creation actions as well. No positive native clipboard control claimed. |
| NOTIFICATION-REGRESSION | PASS | mounted.png then en-dark.png: opening the mounted volume clears Mounted and exposes the automatic status on both. Preserved the explicit clear. |
| INDEPENDENT-IMAGE-AUDITS | PASS | All four normal Files withdrawals, shutdown.json exit 0, VFS settlement before guest S5. Four offline fsck.fat -vn exits 0, 3 files and 18/129022 clusters each. hashes matches the seed SHA-256 recorded in 4D-1 for all four. |
| MILESTONE-2-QUALIFICATION | PASS | Observation-only native gates. Multiple readers retained the same restricted capability; zero delegation masks, unchanged VFS observation contract and post-query refusals provide no issuance or restoration path. Hosted suite exception below. |
| MILESTONE-3-READINESS | BLOCKED | No runtime authorization, admission expansion, formatting or milestone 3 work. |

Hosted: files-rtl 35 PASS / 1 ignored; UI 278 default and 279 svg PASS;
libc file_ops and volume_access 10 PASS. VFS **PARTIAL**: 106 PASS,
historical boot_root_seed_precedes_registration_and_writable_service_publication
**FAIL** again (ui-vfs). Both audit_vfs_cutover.py guards PASS, zero
references and zero growth. Ordinary cargo build --offline -p sunlight-kernel
restored **PASS** (ordinary-final, 4m02s). Retain the initial discovery
assertions before Files logged inventory, cursor misses, incorrect launch
frames and rejected commands; no failed input treated as a storage result.
Full USB matrix **NOT_RUN**. Desktop mutations, reboot persistence,
physical and production writable readiness remain **BLOCKED**.
