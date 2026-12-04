# SUNLIGHT-CLIPBOARD-01

**PARTIAL.** Native clipboard IPC preserved all 62 bytes of the mixed Unicode
payload between independent clients after the publisher exited. Edit also
published an item that a third process read back exactly. Run accepted ordinary
text before Ctrl+V, then showed neither the pasted item nor the next key.

## Readiness

The FONT-05 error comes from the persistent KV candidate's pre-registration
recovery path. Sunlightd launches the embedded `/sbin/sunlight-kv` as UID/GID
0 with logging (mask 0x80). The candidate has no storage-manager dependency;
the ordinary legacy unit requires sunlight-sm and adds storage-admin. KV checks
the legacy logs before opening the general and broker logs under
`/state/sunlight-kv` in order. Kernel launch provenance identifies embedded
root KV; the copied OPEN marks the two permitted paths as trusted KV.
[VFS open](../../services/vfs_server/src/directory.rs#L380) returns
`PermissionDenied` (native `Access`) when that path does not resolve on a trusted
state attachment. Root and a FAT label alone do not confer that authority.
The aggregate startup log does not encode the syscall or path; the first
general-log OPEN is the source-level diagnosis for an absent trusted mount.

The FONT-05 ISO reproduced `Access` with the data disk alone, with the FONT-06
SUNSTATE image first, and with the 64 MiB replay state image first. The existing
QT-38 boot image plus the authorized 64 MiB fixture registered KV and then clipd.
This isolates a fixture and boot configuration mismatch on the persistent
candidate. It does not show an ordinary legacy release startup regression.
The successful image reports a debug profile; a fresh ordinary release desktop
is still unqualified.

Sunlightd launches `/sbin/sunlight-clipd` as UID/GID 0 with logging and kv-store
(0x880), after KV registration. Clipd owns the current item and history and
stores records through KV under general `clip/` keys, subject to KV record ACLs.
It registers `clipd` then loads history; `history=0 current=0` and the subsequent
round trip establish readiness. No authorization or startup policy was changed.

## Native IPC and widgets

[Serial evidence](clipboard-qualification-evidence/serial.txt) records the
authenticated desktop, PIDs, protocol labels, reply words and returned bytes.
Publish PID 40 sent SET `0xd101`; reply `0xd1ff` assigned item 1. PID 40 exited
with code 0 and was reaped. Retrieve PID 42 sent GET `0xd102`; reply `0xd1ff`
returned item 1 with a 112-byte encoded item, `text/plain`, source
`clip-publish` and a 62-byte payload. The probe compared the bytes directly and
exited 0. The token includes Latin, Persian, Arabic, logical mixed direction,
an unnormalized combining accent, emoji and a newline. Both clients ran from
the same authenticated desktop. The source label is descriptive; ownership
remains with clipd. The processes released their SHM views and were reaped;
global clipboard SHM reclamation was not measured.

[Run](clipboard-qualification-evidence/run-ordinary.png) inserted ordinary
PS/2 key input and launched Edit. [Edit](clipboard-qualification-evidence/edit-self.png)
copied and pasted `clipwidget` into its own second line. In the second Run
reproduction, window 7 (PID 46) displayed
[`beforepastefocusok`](clipboard-qualification-evidence/postclick.png) before
Ctrl+V. The [following screenshot](clipboard-qualification-evidence/postpaste-key.png)
still shows the original text after Ctrl+V and a subsequent `x`.
This reproduces the FONT-06 symptom and narrows the interval: ordinary input
works before the clipboard action. QMP input and scanout establish insertion
and window identity, but do not log the compositor's selected focus on each
event, Run's event receipt, or Run's clipboard call and reply. A blocking
clipboard call is a candidate because the widget calls the blocking IPC API
inline. The exact stage at which Run stops processing input is unconfirmed.

After Edit closed, a third direct GET (PID 49) returned item 2, source
`sunlight-edit`, and exactly `636c6970776964676574` (10 bytes). Its exit code 1
is expected for that read: the probe compares against the original Unicode
token. This separately establishes Edit publication, replacement, lifetime
after close and service responsiveness after the failed Run attempts. It does
not establish successful cross-application text insertion. No functional patch
was applied. A trace correlating key queue/dequeue, widget entry, clipboard
request/reply and insertion on one image is needed before selecting a fix.

The keyboard service decodes PS/2 events; TTY forwards desktop input, display
authenticates the sender and selects a window, and the application's event poll
dequeues its pending input. Display handles pointer activation separately.
The login shell's Shutdown action reached ACPI S5 with both VFS leases released
and zero VFS descriptions and references. The applications were closed through
desktop controls and their processes were reaped.

## Reproduction and limits

Build the two probes with the normal service linker flags:

```sh
RUSTFLAGS='-C link-arg=-Tservices/user-space.ld -C relocation-model=static -C target-cpu=x86-64-v2 -C no-redzone' \
  cargo build -p sunlight-clipd --release --bin clip-publish --bin clip-retrieve
```

Copy the binaries into a private copy of the auxiliary FAT image. Launch
`/mnt/clip-publish` and wait for exit, then launch `/mnt/clip-retrieve` from the
same authenticated desktop. This run reused `target/helios-qt-38/replay.raw` and
copies of `target/helios-qt-12/replay/state.raw` and `target/helios-qt-39/aux.raw`.
Full command and logs are under `target/clipboard-01/`.

Clipd has a shared current item and its request handlers do not partition by
session. The nameserver admits ordinary session clients to clipd. This source
finding does not establish endpoint admission or visibility across two live
sessions. The isolation and unauthorized access experiments were not run.
See the [results ledger](clipboard-qualification-results.json) for the
remaining gates.
