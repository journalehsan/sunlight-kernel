# HELIOS-QT-40: nullable buffer attachment

**Diagnosis: PASS.** In the authenticated desktop the unchanged Qalculate client sent
`wl_surface@6.attach(NULL, 0, 0)` at version 1. All three client-local buffer
slots were empty. XDG surface 8, toplevel 9 had acknowledged serial 1.
There was no native window, pixel extent, presented geometry or pending buffer;
the pending geometry was [0,0,378,291]. The opcode-1, 20-byte handler
looked up zero as an ordinary buffer ID and returned “unknown attachment”.
See `target/helios-qt-40/trace3/serial.log:10565`.

The ring-3 service now distinguishes an unchanged attachment, a pending buffer
and an explicit detach. Attach stages the change. Commit of a mapped detach
drops the native window and owned pixels, retains role object identities and
returns the toplevel to its initial configure lifecycle. Committing without
an attach retains pixels. The existing SHM path copies pixels into compositor
storage before release; a superseded pending attachment does not get a release.
Nonzero IDs still require a connection-local buffer.

Evidence lives under `target/helios-qt-40`. The independent two-frame guest
client exercised buffers 11 and 12. Those captures are not calculator frames.
Both ownership guards and six focused region and geometry tests passed.
The two initial diagnostic builds omitted the QT-39 publication settings and
exited before the requested boundary; trace3 is the diagnostic replay.

**Authentic fixture: PARTIAL.** The Alpine libwayland client in
`fixture2/serial.log` passed regions (PID 39) and attachments (PID 40).
The latter checked NULL before pool creation, SHM release counts, repeated NULL,
pending replacement and remapping with fresh serial 2. Both exited 0. The
fixture guest reached S5 with zero VFS descriptions and references, both
storage parents vacant and 20480 retained DMA bytes per parent. Unknown
nonzero buffer rejection remains enforced in source but was not exercised
by an independent error client. Exact object reclamation, pixel preservation
across a no-change commit and attachment-specific frame callbacks were not
independently measured.

**Qalculate: NULL commit PASS; first frame BLOCKED.** The application committed
NULL twice (`fix/serial.log:10678` and `:10705`). The compositor received no
candidate SHM pool or nonzero attachment and reported no subsequent protocol
rejection. PID 39 returned to ppoll. The precise reason Qt did not submit a
buffer remains undetermined. `fix/after-null.ppm` shows the foreground
terminal, with no calculator contents. Arithmetic, input, redraw, resizing
and normal calculator closure were NOT_RUN.

**Application settlement: PARTIAL.** Operator-initiated session logout ended
the application; the reaper counted 77560 frames and 173 page tables for
PID 39 and zero for its three siblings. Five immutable backing releases
reported refs=0. The driver subsequently failed its assertion that Wayland
had not exited before logout (logout had already occurred). The corrected
application guest did not qualify S5, QEMU exit 0 or both lease releases.
Its VM ledger peak, final region count, final protocol object count and SHM
census are unknown. The fixture shutdown cannot supply those measurements.
The historical six display failures were not re-tested in this run.
