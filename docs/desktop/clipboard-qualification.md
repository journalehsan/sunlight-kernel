# SUNLIGHT-CLIPBOARD-06

**PARTIAL qualification. The Unicode preview and native interaction gates passed.** Independent graphical-session and CLIPBOARD-04 secondary gates remain open.

Clipman renders history summaries through the existing RichLabel and sun-font advanced backend. Each process owns one font context with embedded Inter and Noto Naskh Arabic. The selected row uses the current theme's text and surface colors, and controls and metadata still use the bitmap font. The normal build uses the dark theme. The Clipman-only `light-theme` build uses the toolkit's light theme.

Clipd retains up to four items per live session, with the original payload limit of 2,048 text bytes. The history wire format carries up to 64 bytes of preview text per item. Clipd preserves line breaks in summaries and inserts an ellipsis at a whole grapheme boundary when the byte limit requires truncation. CR and CRLF become LF only in the display summary. Clipman displays at most two complete preview lines at its standard size and clips ink inside the row. The original bytes and logical order remain in clipd. Restore still sends the listed ID and creation timestamp to the session-aware API. Clipd rejects cleared, evicted, and mismatched references.

The CLIPBOARD-05 replay reproduced the timeout during physical motion. The instrumented runs exposed two independent loss paths. TTY timed out waiting for display to accept a physical press, and a report accepted near the mouse driver's deadline could cause the next physical report to reuse the same generation. Display then suppressed that new report as a duplicate. The mouse driver now assigns a distinct generation to every report. Sequenced PS/2 button transitions get the same bounded compositor deadline as keyboard edges, which face the same full-redraw stalls under TCG. The mouse driver's deadline includes the compositor and endpoint lookup budgets. Motion-only reports keep their shorter deadlines. A trace build also tried one retry at the ordinary motion deadline. Both attempts could expire while display was busy. The fixture uses screen-relative QMP Y coordinates and reads the visible row position because the overlay can move after window creation. [Pointer traces before and after the fix](clipboard-qualification-evidence/clip06-pointer-stages.txt)

| Gate | Result |
| --- | --- |
| Persian and Arabic shaping, mixed direction, combining marks, multiline and Inter/Noto fallback | **PASS.** Win+V opened the actual overlay in the authenticated guest. The sample emoji shows a missing-glyph marker with this font pair. The original emoji bytes survived restoration. [Dark](clipboard-qualification-evidence/clip06-dark.png) · [Light](clipboard-qualification-evidence/clip06-light.png) |
| Physical pointer selection | **PASS.** The press reached display 240 ms after TTY received it, beyond the former 100 ms deadline. Generations 4 and 5 carried the press and release for focused window 3 at screen coordinates (640, 472). Clipman received (179, 84), hit item 1, obtained a successful restore reply, and closed. The desktop redrew and Terminal accepted the next command, which verified the restored bytes. [Pointer and IPC serial](clipboard-qualification-evidence/clip06-pointer-serial.txt) · [After closure](clipboard-qualification-evidence/clip06-after-pointer.png) |
| Narrow preview | **PASS.** A qualification build set the initial width to 224 pixels. Its first paragraph reflowed at the smaller width and the row clipped further lines. The host RichLabel tests exercised width changes and parent clipping. [Narrow guest](clipboard-qualification-evidence/clip06-narrow.png) · [Narrow serial](clipboard-qualification-evidence/clip06-narrow-serial.txt) |
| Stable references and byte-exact restoration | **PASS.** Host clipd tests passed stale selection, stable ID and timestamp, CRLF, combining marks, ZWJ graphemes, and a truncated long-text history round trip. The authenticated guest restored the 62-byte fixture, pasted it in Edit, and accepted a subsequent `z`. An independent GET verified all 62 bytes. A separate guest restored a retained 1,967-byte item using Down and Enter and verified every original byte. [Edit](clipboard-qualification-evidence/clip06-edit-paste.png) · [Long-item IPC](clipboard-qualification-evidence/clip06-long-serial.txt) |
| Clipd unavailable and recovered | **PASS.** `sunlightctl stop` withdrew clipd. Existing Clipman PID 43 discarded its cached rows on a refresh below the 10 ms clock resolution and remained responsive to Enter without issuing a restore. After authorized restart it used a fresh lookup and refreshed the same window to empty history in 70 ms. [Unavailable](clipboard-qualification-evidence/clip06-unavailable.png) · [Recovered](clipboard-qualification-evidence/clip06-recovered.png) · [Service IPC](clipboard-qualification-evidence/clip06-service-serial.txt) |
| Focus refresh, clear and reopen, and normal closure | **PASS.** Focus regain triggered a new history request for the same overlay. The long-item guest exercised both clear commands, reopened Clipman after each, and reaped each closed window's process. [Long-item steps](clipboard-qualification-evidence/clip06-long-steps.json) |
| Resource settlement | **PASS.** The long-item guest ended with zero clipd reply views, released leases 1 and 2, and reported zero unresolved VFS descriptions and references before ordinary ACPI S5. QEMU exited 0. [Final serial](clipboard-qualification-evidence/clip06-long-serial.txt) |
| Same-UID service isolation | **PASS, preserved.** The 20-test clipd suite includes independent sessions and revoked references. The CLIPBOARD-05 native two-session evidence remains below. |
| Two independent graphical instances | **NOT_RUN.** Sessiond maintains one active desktop. Same-UID graphical login reattaches to it, and other users receive a busy result while it is active. The independent CLIPBOARD-05 fixture was a TTY session. |
| CLIPBOARD-04 secondary gates | **NOT_RUN.** Pending-operation native fault injection and Advanced TextInput native clipboard interaction remain open. |

### Performance

The stock MiniType ELF is 37,496 bytes. The advanced ELF is 1,413,752 bytes, an increase of 1,376,256 bytes including 590,016 bytes of embedded font data. Clipman uses the native allocator's adaptive heap with a 1 MiB cap. It starts with a 256 KiB extent and can grow to fit the combined catalog, layout and glyph budgets.

| One-item guest sample | MiniType | Advanced preview |
| --- | ---: | ---: |
| App start through window connection | 340 ms | 30 ms |
| First history refresh through summary decode | 170 ms | 140 ms |
| First row drawing | 10 ms | 60 ms |
| Repeated row drawing | <10 ms | <10 ms |
| Sampled mapped RSS | 2,944 KiB | 4,280 KiB |
| Live requested heap at startup | 25 B | 166,569 B |
| Live requested heap after row drawing | 168 B | 177,229 B |
| Accounted layout and glyph mask objects at closure | 0 B | 6,013 B + 4,504 B |
| Repeated Win+V launches with normal closure and process reap | 3 of 3 | 3 of 3 |

These are single overlay samples from instrumented MiniType and advanced builds on the same release-desktop fixture. The guest clock resolves 10 ms increments and the timings include scheduler interference. Treat them as point samples. Heap figures count live allocator requests. RSS samples count mapped present user pages, including shared mappings. The 1,336 KiB difference is the observed whole-process increase. The startup heap difference of 166,544 bytes includes registration and fixed cache storage. The net difference after the first row is 177,061 bytes. The cache accounting excludes allocator metadata and face registration. Compare this with the font blob size separately. The [machine-readable ledger](clipboard-qualification-results.json) records the status of sampled RSS and repeated launches.

### Validation

The native services and both Clipman theme builds compiled. Host results were **PASS** for clipd (20), IPC (176), sun-font (13 unit and 4 integration tests), and sunlight-ui (295 with app and RichLabel). The compositor's 4 targeted pointer tests passed. Its full binary suite reproduced the same 6 CLIPBOARD-04 failures, with 85 passing. The mouse and TTY host tests were **BLOCKED** by duplicate `panic_impl` definitions under the host test harness. Native input testing used physical QMP devices. One final-build boot stalled during desktop startup. A second boot of the same ISO completed the pointer gate. Three launch and close cycles passed in the separate dark run.

---

# SUNLIGHT-CLIPBOARD-05

**PARTIAL qualification, with the primary text workflow passing.** Clipman uses the authenticated desktop session's clipboard history. The daemon owns the current item and up to four retained entries per live session. It resolves every command from the IPC caller's authenticated session ID and epoch.

## Existing integration audit

| Area | Behavior at the start of CLIPBOARD-05 |
| --- | --- |
| Entry points | The embedded `/bin/sunlight-clipman` binary opens a 360 × 420 overlay. Win+V asks the compositor to open, focus, or close the overlay. Clipman has no resident service unit. |
| Current item and history | Clipman sent `LIST_CLIPBOARD_HISTORY` to `clipd` and marked the current row using `is_current`. The user could browse with Up and Down, hover, and activate a row with Enter or a click. |
| Restoration | `SELECT_CLIPBOARD_HISTORY_ITEM` promoted the chosen ID to the current clipboard item and moved it to the front. Clipman closed after selection. Applications pasted through the normal clipboard GET path. |
| Refresh | Clipman loaded on process start. There was no change subscription or timed refresh. |
| Clear and delete | Clipman offered no clear or per-item delete UI. The existing `sunlight-clip clear` and `clear-history` commands cleared the current selection and all retained entries respectively. |
| Preview | Rows displayed a bounded, single-line summary, kind, MIME, byte size, age, and current marker. Text previews flatten control characters. The existing bitmap glyph set is ASCII. |
| Dependencies | `sunlight-ui` for the overlay, `sunlight-ipc` for native process support, `sunlight-libc` for the application runtime, and `sunlight-clipd` for the summary wire decoder. Clipman had no direct KV calls or KV declaration. |
| Legacy persistence | Old clipd used the shared `sunlight-kv` endpoint with `clip/curr`, `clip/hist`, and `clip/i/<eight-digit hex ID>`. Removing that backend removed persisted history across daemon runs and logins. The LIST/SELECT protocol remained. The ordinary Win+V launch needed to move out of the system compositor so the child could inherit authenticated membership. |

The initial source audit confirmed history semantics directly. SET inserts at the front and selects the new ID. SELECT can restore and reorder a previously retained entry. The existing per-session bound of four includes the current entry. The legacy global state supported up to 32 entries.

## Integration

- The compositor forwards Win+V to the authenticated Vortex Shell when it needs to launch Clipman. Vortex starts the embedded app with inherited live-session membership. The compositor still handles the toggle and focus behavior.
- Clipman uses shared `sunlight-ui::clipboard` client functions for history reads and selection. Reads reuse the bounded page-copy and release path used by allocation-free text paste. Calls time out if the endpoint is unavailable.
- The app refreshes on open and on focus regain. Ordinary copying in Edit and switching back to Clipman uses existing focus events. The app keeps no periodic refresh timer. A change published while Clipman remains focused is picked up on the next focus or open.
- Clipd validates session identity before reading the session table. Selection carries the listed item ID and creation timestamp to reject stale entries and reused IDs after service restart. Legacy index and ID selection remain supported. An evicted or cleared item produces a stale-selection message and refresh.
- The content and its preview have separate representations. Clipd preserves logical UTF-8 bytes in the retained payload. The row uses a bounded single-line summary. Clipman and clipd use the reclaiming libc allocator so repeated refresh and eviction release their working allocations.
- Session reclamation continues while clipd is idle and owns reply views or clipboard state. The existing ReplyLedger settles service views on the caller's next request, exit, or ledger eviction. Clipman releases its mapped view after the bounded copy.

## Qualification

The release desktop was driven through QEMU keyboard and pointer devices using the established SUNSTATE and private FAT fixtures. QEMU used TCG because the environment has no KVM device. The guest used the ordinary release kernel with the dedicated legacy-state fixture enabled.

| Gate | Result |
| --- | --- |
| Authenticated Win+V launch, empty open, close and reopen | PASS. A fresh overlay issued one history request on activation. |
| Edit copy, Clipman preview and replacement | PASS. The same Clipman PID showed one row, then refreshed to two rows on focus regain with `beta-token` current and `alpha-token` retained. |
| Keyboard selection, Edit paste, subsequent input | PASS. Down and Enter restored item 1. Edit GET returned item 1 and the guest capture shows `alpha-tokenz`. |
| Stale or foreign item reference | PASS in clipd host coverage for evicted, cleared, mismatched and colliding references. Native forged session metadata is covered by the two-session fixture. |
| Dependency cleanup | PASS. Clipman's native dependency tree has no KV package. Its unused direct `heapless` dependency was removed. |
| Unicode and multiline payload | PASS. The guest restored and pasted a 62-byte fixture containing Persian, Arabic, Latin, a combining mark, an emoji and a newline. A subsequent GET matched all 62 bytes. [Edit paste](clipboard-qualification-evidence/clip05-unicode-paste.png) |
| Persian, Arabic and mixed-direction preview | FAIL. The release overlay displays the Latin portions of the test string. Its existing ASCII bitmap font has no Persian or Arabic glyphs or bidi shaping. [Guest preview](clipboard-qualification-evidence/clip05-unicode-multiline.png) |
| Clear and reopen | PASS. The existing CLI current clear retained the history row without the current marker. Clearing history then produced an empty overlay on reopen. [Current cleared](clipboard-qualification-evidence/clip05-cleared-current.png) · [History cleared](clipboard-qualification-evidence/clip05-cleared.png) |
| Physical pointer selection | FAIL in the QEMU guest. Real relative movement placed the pointer over a history row. The subsequent button events produced a TTY input-router timeout and no selection IPC. Keyboard selection passed separately. [Pointer over the row](clipboard-qualification-evidence/clip05-pointer.png) · [Unicode, clear and pointer serial](clipboard-qualification-evidence/clip05-unicode-serial.txt) |
| Service unavailable | NOT_RUN in the guest. Source inspection confirms bounded nameserver lookup and IPC deadlines, stale rows discarded on failed refresh, and an unavailable UI. |
| Host suites and native builds | PASS for clipd (18), IPC (176), sessiond (27), and sunlight-ui (278 default and 295 with `app,rich-label`). Clipman, the clipboard CLI, display and Vortex release builds passed. |
| Display binary host suite | FAIL, 85 passed and the same six historical failures listed in CLIPBOARD-04. |

[Empty overlay](clipboard-qualification-evidence/clip05-empty.png) ·
[First copied item](clipboard-qualification-evidence/clip05-alpha.png) ·
[Same-window focus refresh](clipboard-qualification-evidence/clip05-focus-refresh.png) ·
[Restored paste and next keystroke](clipboard-qualification-evidence/clip05-restored-paste.png) ·
[Desktop serial](clipboard-qualification-evidence/clip05-desktop-serial.txt) ·
[IPC trace](clipboard-qualification-evidence/clip05-trace.txt)

### Session and resource evidence

- **PASS** Same-UID sessions `1/1` and `2/1` returned different contents even though each allocated item ID 1. The fixture ignored forged session metadata, denied the revoked orphan caller, reclaimed B, and confirmed fresh session `3/1` starts empty. Clipman displays A's text in the graphical session. Session B's actual Clipman window is **BLOCKED** by the fixture topology. It gives B an independent TTY because same-UID graphical login reattaches to the existing desktop. A dedicated native forged item-ID selection was **NOT_RUN**. [Session A overlay](clipboard-qualification-evidence/clip05-session-a.png) · [Session A IPC](clipboard-qualification-evidence/clip05-session-a-serial.txt) · [Two-session steps](clipboard-qualification-evidence/clip05-session-steps.json) · [Two-session serial](clipboard-qualification-evidence/clip05-session-serial.txt)
- **PASS** The desktop run settled 2 of 2 clipd request views and 4 of 4 reply views, with zero outstanding views or allocation/release failures after app teardown. Both VFS storage leases were released, with zero unresolved descriptions and references before ordinary ACPI S5. QEMU exited 0. Kernel-global SHM accounting remains **PARTIAL** because the exact census is scoped to clipd. [Desktop serial](clipboard-qualification-evidence/clip05-desktop-serial.txt) · [Desktop steps](clipboard-qualification-evidence/clip05-desktop-steps.json)

## CLIPBOARD-04 secondary gates

- **NOT_RUN** Native pending-operation races and fault injection for source or destination death, revocation during a parked IPC, reply-delivery failure, and SHM allocation failure.
- **NOT_RUN** Native Advanced TextInput keyboard and pointer interaction. Its CLIPBOARD-04 host tests and earlier evidence remain below.

---

# SUNLIGHT-CLIPBOARD-04

**PARTIAL — primary objective PASS.** This milestone closed the authority and
ownership gaps left open by CLIPBOARD-03 without changing the qualified
clipboard architecture. The trusted-image audit found two authority gaps (the
early image-load path did not save/clear/restore the clipboard marker, and two
spawn/exec syscall paths stamped the KV marker but not the clipboard marker);
both are fixed. The SHM audit found a real one-page-per-byte-reply
leak: clipd allocated and mapped every reply page but never released its own
view. A per-caller reply ledger now releases that view, and the native census
shows `reply_allocs=48 reply_releases=48 outstanding_reply_views=0` with zero
failures. The obsolete `kv-store` capability and KV startup ordering were
removed from the clipd service unit.

The CLIPBOARD-01/02/03 results are preserved: the allocation-free client path,
session-aware ownership, two-session isolation, unauthorized-caller rejection,
revocation reclamation, both VFS storage leases, ACPI S5 and QEMU exit 0 all
still pass. The native two-session fixture was re-run against the new image and
passed all 20 steps.

Two secondary gates remain **NOT_RUN** and are reported honestly:

- Native pending-operation races (destination death before GET reply, source
  death during SET, revocation mid-request, failed reply delivery, allocation
  failure). Clipd is single-threaded and serializes requests; the deterministic
  parts are covered by new host tests, but no concurrent interleave was driven
  at runtime.
- Native Advanced TextInput guest interaction. The existing feature-gated demo
  (`sun-font/src/bin/richdemo.rs`, `TextInput::with_advanced_font`) was
  identified, but rebuilding it for the native-std target, staging the font
  fixture and driving real keyboard/pointer events was not completed in this
  milestone. Host coverage for the advanced paste path was added instead.

## Gate summary

| Gate | Result |
| --- | --- |
| CLIPBOARD-01/02 allocation-free paste (preserved) | PASS |
| CLIPBOARD-03 two-session isolation (re-run) | PASS |
| Trusted clipd image gating of syscalls 186/187 | PASS (source + native) |
| Marker cleared on exec / not transferable | PASS (source + host) |
| Marker set only for exact embedded image | PASS (source) |
| Fork cannot transfer authority | PASS (fork disabled) |
| Caller credentials bound to kernel IPC badge | PASS (source + native) |
| PID reuse / generation cannot expose another caller | PASS (source) |
| Session id/epoch checked against live authority | PASS (source + native) |
| Invalid/revoked identities fail closed | PASS (native) |
| Request/reply SHM categories separated | PASS (implementation) |
| Clipd reply-view release (leak fix) | PASS (native census) |
| Repeated GET without retained clipd view growth | PASS (native census) |
| Kernel-global clipboard SHM isolation | PARTIAL (no per-clipboard kernel counter) |
| Replacement before reply consumption | PASS (host) |
| Source death during SET (copy-out) | PASS (host) |
| Revocation during pending request | PASS (host) + NOT_RUN (native interleave) |
| Session table exhaustion + slot reuse | PASS (host) |
| Allocation failure / failed delivery | NOT_RUN |
| Advanced TextInput guest clipboard | NOT_RUN |
| Advanced TextInput paste host coverage | PASS |
| Obsolete kv-store dependency removed | PASS |
| Fresh release desktop + ACPI S5 + QEMU exit 0 | PASS |
| Exact resource settlement (both VFS leases) | PASS |

## 1. Trusted clipd authority boundary

### Syscalls and gating

- `ClipboardGetCallerCredentials` (186) and `ClipboardSessionLive` (187) both
  return failure unless `sched.current_process().trusted_clipboard_service` is
  set
  ([syscall.rs](../../kernel/src/arch/x86_64/syscall.rs#L5705),
  [syscall.rs](../../kernel/src/arch/x86_64/syscall.rs#L5733)).
- The marker is granted only to the exact embedded image path
  (`/sbin/sunlight-clipd` or `/usr/sbin/sunlight-clipd`), uid 0, and only when
  the kernel can resolve embedded bytes for that path
  ([spawn.rs](../../kernel/src/process/spawn.rs#L99),
  [spawn.rs](../../kernel/src/process/spawn.rs#L1883)).
- A user program cannot obtain the authority by naming itself
  `sunlight-clipd`: the path check is paired with `embedded_bytes_for_path`, so
  a replacement executable on disk does not match the embedded image.
- `service_identity::CLIPBOARD` is stamped for the same path, but the
  credential syscalls gate on the boolean marker, not on the identity key.

### Lifecycle transfer

- `withdraw_exec_image_roles()` clears `trusted_clipboard_service`
  ([exec_authority.rs](../../kernel/src/process/exec_authority.rs#L22)).
- `restrict_account_member_roles()` also clears it for authenticated account
  members ([exec_authority.rs](../../kernel/src/process/exec_authority.rs#L8)).
- **Fix:** the early `load_exec_image` path saved/cleared/restored the KV marker
  but not the clipboard marker. The normal `activate_on_success` exec path
  already withdrew it via `withdraw_exec_image_roles`; this closes the
  unpublished-spawn path too. It now saves `old_trusted_clipboard_service`,
  clears it before image preparation, and restores it only when image
  preparation fails
  ([spawn.rs](../../kernel/src/process/spawn.rs#L271)).
- **Fix:** `sys_exec` and `sys_spawn` stamped `trusted_kv_service` but not
  `trusted_clipboard_service`, so a clipd launched through those paths would
  have failed closed (denied) rather than escalated. Both now apply the same
  embedded-image + uid-0 rule
  ([syscall.rs](../../kernel/src/arch/x86_64/syscall.rs#L4404),
  [syscall.rs](../../kernel/src/arch/x86_64/syscall.rs#L5006)).
- Fork cannot transfer the marker: `fork_current_process` returns
  `ForkError::Unsupported` before touching state
  ([fork.rs](../../kernel/src/process/fork.rs#L12)).
- Process reuse cannot transfer it: the marker is a process field cleared on
  exec and set only by a fresh trusted launch; a new process starts with it
  false.

### Caller binding and identity

- Clipd resolves the caller from the kernel-populated IPC `badge` (caller PID),
  never from a request word
  ([main.rs](../../services/sunlight-clipd/src/main.rs#L233)).
- The kernel returns the target PID and address-space generation, so a reused
  PID does not alias an older identity.
- The session id/epoch come from `Process::account_membership`, filtered by
  `session_allocation_live`; a process with no live session reports zero, which
  `SessionKey::new` rejects
  ([lib.rs](../../services/sunlight-clipd/src/lib.rs#L412)).
- Reclamation calls `ClipboardSessionLive` for each stored key, so a revoked
  session is dropped before the next request is served.

### Native negative results (re-run)

From `clip04-session-serial.txt`:

```text
[CLIPD] request badge=41 uid=0 gen=98 session=1/1 label=0xd101
[CLIPD] request badge=43 uid=0 gen=102 session=2/1 label=0xd102
[CLIP03] B CROSS-SESSION-GET PASS
[CLIP03] B FORGED-METADATA PASS
[CLIPD] reply label=0xd1fe w0=7 w1=0 caps=0 sessions=1
[CLIP03] ORPHAN UNAUTHORIZED PASS
[CLIPD] reclaim sessions=1 remaining=1
[CLIP03] C RECLAIM PASS
```

- A forged session word was ignored; clipd answered for the kernel-derived
  `2/1`.
- The orphan child of a revoked session held only the nameserver capability and
  was rejected with `ERR_UNAUTHORIZED = 7`.
- Same-UID sessions `1/1` and `2/1` retained independent content.
- A fresh session `3/1` started empty after `2/1` was reclaimed.

## 2. Clipboard SHM ownership accounting

### Categories

The clipd counters are deliberately separate and are not compared across
categories:

| Category | Counter |
| --- | --- |
| Request pages clipd mapped | `request_pages` |
| Request pages clipd released | `request_releases` |
| Request release failures | `request_release_failures` |
| Reply pages clipd allocated | `reply_allocs` |
| Reply token transferred to caller | `reply_transfers` |
| Clipd's own reply view released | `reply_releases` |
| Reply release failures | `reply_release_failures` |
| Reply allocation failures | `reply_alloc_failures` |
| Clipd-owned reply views still outstanding | `reply_allocs - reply_releases` |

### Leak found and fixed

`shm_alloc` maps the page in clipd and returns a token; the caller maps a
second view and frees it. CLIPBOARD-03 never freed clipd's own view, so one
page per byte reply stayed mapped in clipd until the daemon exited. The old
`shm_reply_allocs=47` figure therefore represented 47 retained clipd views, not
47 settled pages.

`ReplyLedger` now tracks one reply token per caller. Clipd releases a caller's
previous view when that caller issues its next request (safe because `ipc_call`
is synchronous), and the idle sweep releases views whose caller process is
gone
([lib.rs](../../services/sunlight-clipd/src/lib.rs#L326),
[main.rs](../../services/sunlight-clipd/src/main.rs#L103)).

### Native census

Final census from `clip04-trace.txt`:

```text
[CLIPD] shm census request_pages=2 request_releases=2 request_release_failures=0 \
  reply_allocs=48 reply_transfers=48 reply_releases=48 reply_release_failures=0 \
  reply_alloc_failures=0 outstanding_reply_views=0 tracked=0 sessions=1
```

- Two `SET`s produced two request pages, both released, zero failures.
- 48 byte replies produced 48 allocations and 48 transfers; all 48 clipd views
  were released; zero allocation or release failures; zero outstanding views.
- During the bounded unauthorized polling loop the census showed
  `outstanding_reply_views=1 tracked=1`: exactly the one in-flight reply for the
  current caller, which drops to 0 on the caller's next request or when the
  caller exits. It never accumulated.

### Boundary

This census is exact for clipd-owned views. It does not by itself count the
caller's view; the shared `get_item_into` path frees the caller view before
returning, and the kernel `cleanup_shared_pages` reclaims any view left by an
exiting process. There is no clipboard-tagged kernel shared-region counter, so
a kernel-global isolation figure is **PARTIAL / NOT_RUN**.

## 3. Pending-operation lifecycle

Clipd is single-threaded and handles one request at a time. Deterministic host
tests now cover the states that do not require a concurrent interleave:

- **Replacement before reply consumption:** a reply is encoded from a snapshot;
  a later `SET` cannot mutate the encoded bytes
  (`encoded_reply_snapshot_survives_later_replacement`).
- **Source death during SET:** `decode_set_request` copies the payload out of
  the caller page, so mutating the page afterwards leaves the item intact
  (`set_request_bytes_are_copied_out_of_the_caller_page`).
- **Revocation during a pending request:** `retain_live` drops the revoked
  session before the next request; the freed slot is reusable
  (`revoked_session_is_unobservable_and_slot_is_reused`).
- **Session table exhaustion + reuse:** the table fails closed at
  `MAX_SESSIONS` and accepts a new session after reclamation
  (`session_table_is_bounded_and_reclaims_terminated_sessions`).
- **Destination death before reply:** the reply ledger drains a dead caller's
  view (`reply_ledger_drains_only_dead_callers`).

Not driven at runtime: a true concurrent destination/source death while a call
is parked, failed reply delivery, and injected allocation failure. These remain
**NOT_RUN**; the source argument is that the kernel drops a reply to a dead or
stale target and clipd's ledger/sweep reclaims its own view, while
`reply_with_bytes` maps an allocation failure to `ERR_INTERNAL` and increments
`reply_alloc_failures`.

## 4. Advanced TextInput

The existing feature-gated demonstration is
[`sun-font/src/bin/richdemo.rs`](../../sun-font/src/bin/richdemo.rs), which
constructs `TextInput::<512>::with_advanced_font(&body)` alongside a default
MiniType `TextInput`. It is not a shipped application; it is gated behind
`std,rich-label`.

Added host coverage:

- `advanced_paste_preserves_mixed_script_and_combining_marks`: Persian + Latin +
  U+0301 are stored as the exact logical UTF-8 bytes.
- `advanced_paste_replaces_the_selection`: select-all then paste replaces the
  selection.
- `advanced_single_line_rejects_multiline_paste`: retained.

Native guest interaction (copy/paste between independent applications, pointer
selection, continued input after paste) is **NOT_RUN**. Rebuilding `richdemo`
for the native-std target, staging `/boot/reg.ttf`, `/boot/arab.ttf` and
`/boot/bold.ttf`, and driving real keyboard/pointer events through the desktop
was not completed in this milestone. The default MiniType TextInput and the Run
`NoAlloc` paste path are unchanged.

## 5. Obsolete dependency cleanup

The clipd service unit in
[sunlightd/src/main.rs](../../services/sunlightd/src/main.rs#L626) declared
`Capability=kv-store` and `After=/Requires=sunlight-kv.service` even though the
CLIPBOARD-03 change removed the KV mirror. `sunlight-clipd/Cargo.toml` depends
only on `sunlight-ipc` and `sunlight-libc`; no code references KV. The
capability and the KV ordering were removed. Clipd registers with the init
nameserver independently, so no legitimate startup or ordering requirement was
lost. KV authorization and all unrelated KV consumers are unchanged.

## 6. Technical debt (separate from clipboard)

The TTY `exit` builtin returns the frontend to the login prompt but leaves its
shell process running. The native fixture therefore terminates the lingering
shell with `clip-session-kill <pid>` to make the broker observe a real session
termination. This is a pre-existing TTY frontend lifecycle defect, not a
clipboard authorization defect, and it is not redesigned here.

Keep three events distinct:

- **Session revocation** removes the broker session and its grants.
- **Shell process termination** ends the process; it is what makes the broker
  observe the participant gone in the fixture.
- **Clipboard content reclamation** drops clipd's per-session state on the next
  sweep after revocation.

## 7. Final validation

### Host tests (this run)

| Target | Result |
| --- | --- |
| `sunlight-ipc --lib` | PASS, 176 |
| `sunlight-clipd --lib` | PASS, 16 |
| `sunlight-kv --lib` | PASS, 27 |
| `sunlight-edit --lib` | PASS, 4 |
| `sun-font --features rich-label --lib` | PASS, 13 |
| `sunlight-ui --lib` | PASS, 278 |
| `sunlight-ui --features app,rich-label --lib` | PASS, 295 |
| `sunlight-sessiond --lib` | PASS, 27 |
| `sunlight-kernel --lib` | PASS, 243 |
| `sunlight-display --bin sunlight-display` | FAIL, 85 passed / 6 failed (historical) |
| `init` / `tty_server` / `kbd` / `calculator` bin host harness | BLOCKED: duplicate `panic_impl` |

The six compositor failures are the unchanged historical set:

- `ambient_shadow_falloff_is_wider_and_monotone`
- `compact_close_hit_test_only_exposes_close_button`
- `compact_close_minimize_hit_test_exposes_minimize_and_close_only`
- `inactive_workspace_windows_do_not_receive_hit_tests`
- `maximize_vs_restore_hit_zone_same_rect`
- `move_resize_and_hide_damage_complete_old_effect_region`

The duplicate-`panic_impl` host harness conflict is a pre-existing limitation,
recorded separately from product behavior.

### Native runtime

- ISO `target/clipboard-03/sunlightos-clip04.iso` (release kernel,
  `SUNLIGHT_TRUST_LEGACY_STATE=1`, SUNSTATE state image, private aux FAT with
  the CLIPBOARD-03 probes).
- Authenticated desktop login; clipd registered.
- Two-session fixture: **20/20 steps PASS**
  ([clip04-session-steps.json](clipboard-qualification-evidence/clip04-session-steps.json)).
- SHM census: `outstanding_reply_views=0`, zero allocation/release failures.
- Both VFS storage leases settled and released (`lease=1`, `lease=2`);
  `before descriptions=0 refs=0`; `settlement confirmed before ACPI S5`.
- ACPI S5 reached; QEMU exit code 0.
- Serial: [clip04-session-serial.txt](clipboard-qualification-evidence/clip04-session-serial.txt);
  trace: [clip04-trace.txt](clipboard-qualification-evidence/clip04-trace.txt).

## Preserved evidence

CLIPBOARD-02 (`clip02-*`, `serial.txt`) and CLIPBOARD-03
(`clip03-session-serial.txt`, `clip03-trace.txt`, `clip03-session-steps.json`)
remain under `clipboard-qualification-evidence/`. The wire format, widget paste
path and Run allocator were not changed.

## Limits

- No clipboard history, image/file clipboard, or Helios Wayland bridge.
- No privileged cross-session clipboard operation.
- Native pending-operation races and native Advanced TextInput interaction
  remain NOT_RUN.
- Kernel-global clipboard SHM isolation is PARTIAL; only clipd-owned views have
  an exact census.
- No source commit or push.
