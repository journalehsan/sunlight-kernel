# SUNLIGHT-TIME-Y2038-01A

Continues [SUNLIGHT-TIME-Y2038-01](sunlight-time-y2038-01.md). The
[results ledger](sunlight-time-y2038-01a-results.json) distinguishes native
observations from host tests and source review. Evidence is under
`target/time-y2038-01a/`. The host clock was not changed.

## UTC setting and civil range

Commit `4446a55b0` introduced syscall 97's setter with “reasonable
administrative bounds”: January 1, 2000 to January 1, 2100 inclusive. The cap
was a literal policy check in `rtc::set_unix_time`. It was neither an
integer limit nor a CMOS write constraint. January 1, 2100 itself worked;
the following second failed.

System Preferences → Date & Time uses `TimeClient` and the existing
`SYNC_NTP` IPC request to `timed`. It offers synchronization and zone
selection, not arbitrary date entry. `timed` resolves the server and exchanges
a UDP packet via `net_server`, validates samples and applies its step policy,
then calls native syscall 97. That syscall retains its existing `timed` caller
gate and return convention. It updates the UTC base and the associated
monotonic tick baseline as one snapshot. It does not update CMOS, timer
hardware, scheduler counters, or pending deadlines.

| Path | Qualified contract or representation |
| --- | --- |
| Administrative UTC step | January 1, 2000 through December 31, 9999 23:59:59 UTC, inclusive (`946684800..=253402300799`). The existing lower bound remains. Out-of-range values, including the unavailable sentinel, fail before any clock change. |
| Running UTC | Read through syscall 81 or native/Linux realtime `clock_gettime`. Whole seconds continue to advance using checked arithmetic; crossing year 10000 does not wrap the raw time or freeze it. The civil conversion then rejects it. |
| CMOS boot | Stable UTC snapshot decoded using BCD or binary fields, with an ACPI century register if present. No-century pivot admits 1970–2069 only; binary low-year values over 99 are invalid. The 1970–9999 conversion range is a software decoder limit and says nothing about physical RTC accuracy, calendar rollover, or persistence. |
| RTC persistence | There is no production CMOS write path. Synchronization publishes `rtc_updated=false`; a reboot re-reads the RTC. Year 9999 was observed in QEMU CMOS and software UTC only. |
| Timezone and calendar | The timezone service projects unsigned Unix seconds to checked local civil values, 1970–9999. Checked addition rejects a zone offset whose result leaves the range. The service uses its existing unavailable reply; the wire layout is unchanged. System Preferences suppresses an unavailable preview. Calendar uses the bounded decomposition instead of iterating unchecked over years on a missing clock. Named zone rules retain their existing month-based DST approximation. |
| libc | LP64 `Timespec` uses separate signed 64-bit seconds and nanoseconds. Realtime reads do not flatten the fields into one nanosecond value. A signed 64-bit Unix nanosecond count ends at April 11, 2262 23:47:16.854775807 UTC; this is not a seconds limit. Absolute sleep and receive use a distinct monotonic nanosecond domain. |
| Filesystems | SunFS revision 2 keeps signed 64-bit seconds plus 32-bit subsecond storage. FAT keeps its 1980–2107 packed dates and two-second granularity. Codec tests do not establish that every mounted VFS or libc timestamp API preserves the range. No format changes. |

## NTP reference and acceptance

The 32-bit NTP seconds field repeats every 2³² seconds (RFC 5905, §6). For a
reference strictly within half that interval of the true time, nearest-era
unfolding must recover the correct seconds and fraction. An exact half-era
tie and a missing reference fail. The all-zero wire timestamp is unspecified;
zero seconds with a nonzero fraction is usable. The existing maximum offset,
sample agreement and packet checks are separate gates. A valid-looking RTC
that is wrong by a whole era can still produce a plausible alias; packet
validation and the ten-year offset check cannot prove the era or authenticity.

The reference is the running UTC clock, which retains its last accepted step
across a `timed` process restart. Before a step it advances from a structurally
valid RTC. The RTC's proximity must be independently established for a
qualification run. If boot RTC validation fails, `timed` refuses to construct
the NTP request rather than assuming an era. Build version strings have no
established freshness or provisioned trust and are not used.

Sunlight KV could store a small versioned observation with an authenticated
writer and integrity and freshness policy. Its runtime durability depends on
the published backing store (the RAM backend does not survive reboot);
normal startup must continue while KV is down, late or volatile. A last-good
stamp without an upper bound on powered-off time is a lower bound, not
necessarily a valid reference. In particular, ordinary NTP results do not
become trusted merely by persisting them. No new key, ACL, blocking boot
lookup, or fallback was introduced.

## Native NTP evidence

Each matrix row used its own BIOS/TCG guest, two CPUs, a nearby QEMU RTC base
and a private Ethernet socketpair. The local peer served DHCP, DNS and UDP/123
on an isolated link with no uplink. The guest used its production `timed`,
resolver and `net_server` UDP exchange. The DNS names seen in guest logs
returned the private peer only. See `matrix/*/{peer.jsonl,serial.log,result.json}`.

| Requested UTC | Selected era | Server Unix seconds | Resulting UTC seconds |
| --- | ---: | ---: | ---: |
| 2026-12-19 00:00:00 | 0 | 1797638400 | 1797638400 |
| 2036-02-07 06:28:14 | 0 | 2085978494 | 2085978493 |
| 2036-02-07 06:28:17 | 1 | 2085978497 | 2085978497 |
| 2038-01-19 03:14:07 | 1 | 2147483647 | 2147483647 |
| 2038-01-19 03:14:08 | 1 | 2147483648 | 2147483648 |
| 2040-01-01 00:00:00 | 1 | 2208988800 | 2208988800 |
| 2100-03-01 00:00:00 | 1 | 4107542400 | 4107542400 |
| 2106-02-07 06:28:16 | 1 | 4294967296 | 4294967296 |
| 2262-04-11 23:47:17 | 2 | 9223372037 | 9223372036 |
| 2400-02-29 00:00:00 | 3 | 13574563200 | 13574563200 |
| 9999-12-31 23:57:00 | 59 | 253402300620 | 253402300620 |

The server's Unix seconds are unfolded exactly. The production exchange
accounts in milliseconds; the wall setter uses whole seconds and the
existing client uses its monotonic-derived originate fraction. Two recorded
wall bases were one second below the server seconds. A wrong originate token
failed validation, a silent peer timed out, and an invalid boot RTC (1965)
failed with `ClockUpdate` without sending an NTP request. No wall steps were
recorded in any of the three negative controls. For all 11 successful cases,
the captured .750-second wire fraction, the originate token, and the measured
delay reconstruct the exact offset logged by `timed` (`fraction-proof.log`).

## Deadlines, restart and desktop

The native probe used syscalls 194 (monotonic clock), 195 (absolute sleep), and
196 (receive until deadline), using the ordinary release image. Each step was
requested through the normal `timed` IPC. All three worker processes were
sampled blocked before the request; the kernel timestamp placed each step
before the deadline. Each cycle had one sleep completion and one receive
timeout at or after the deadline, plus one received and acknowledged message
before it. It checked that there was no extra delivery and that an endpoint
could not be used after destruction. All 18 workers exited normally and reaped
with no IPC entries to clear.

| Case | Before UTC seconds | Stepped UTC seconds |
| --- | ---: | ---: |
| Forward 1 second | 2085978251 | 2085978252 |
| Backward 1 second | 2085978269 | 2085978268 |
| Forward 1 hour | 2085978283 | 2085981883 |
| Backward 1 hour | 2085981898 | 2085978298 |
| Across 2036 | 2085978315 | 2085978497 |
| Across 2038 | 2085978513 | 2147483648 |

The probe recorded 2,352 monotonic observations with zero backward reads, no
early timeouts and no lost or duplicate completions. Its logical scheduler
runtime, telemetry timestamp, and uptime were nondecreasing, and the native
libc realtime read agreed with the stepped seconds and returned a separate
nanosecond field. After the probe exited, `sunlightctl restart timed` replaced
PID 34 with 63. The new process registered and synchronized at the post-2038
epoch using the running UTC clock. The desktop booted normally; the guest
wrote ACPI S5 and QEMU exited zero. Evidence is under
`desktop-suite/deadlines/`, including `correlated-deadlines.json`.

The media sink derives position and duration from PCM frame counts and uses
monotonic progress deadlines. The Melody Mina visualizer and the display
motion path use monotonic ticks. These dependencies were inspected and the
38 media host tests passed; a paired native playback or animation capture
during a wall step was not run.

The v6 telemetry reader originally recognized the appended data in
`read_page` but rejected version 6 in live initialization. The reader now
admits v6, retaining v3–v5 admission and the saturated legacy fields. The
native probe read v6 and advancing process uptime (2 through 86 seconds),
sampled newly created workers, and confirmed exit/reap. The Tasks Monitor
suite exercised its actual decimal formatter at `u32::MAX + 1` and
`u64::MAX`; the synthetic v5/v6 buffers verify legacy compatibility and
full-width reading. No synthetic counters were installed in the live kernel.

The ordinary Tasks Monitor opened as PID 41, displayed live telemetry and
refreshed on its normal 1,000 ms interval. See
`tasks-keyboard/tasks-first.png` and `tasks-keyboard/tasks-refresh.png`.
The screenshots establish live readings and refresh. Per-process uptime
values are verified by the separate native reader and host formatter, not
by the screenshots. The app's normal close shortcut detached the last
window. The existing lifecycle policy sent SIGTERM and reaped PID 41
(755 frames, 10 page tables and one IPC entry settled), removed the app
instance and then cleanly shut the guest down through ACPI S5.

For reproducibility, `tools/time-y2038-peer.py` records per-guest commands,
serial and packet evidence; `tools/time-y2038-probe/` is the native deadline
and telemetry probe. Early failed fixtures are retained separately:
socket setup restrictions, one probe arming cutoff, and launcher or pointer
automation failures. They are not counted as successful runs. The final
`timed` release build replaces the diagnostic formatter's heap allocation
with a bounded stack buffer; the full native matrix predates that
logging-only change.

## Qualification decisions

| Gate | Decision |
| --- | --- |
| NTP 2036 rollover | Pass on isolated production NTP path with a known nearby reference. Unconditional recovery from an arbitrary RTC remains unsupported. |
| Unix Y2038 | Pass for native synchronization and wall steps on both sides; LP64 libc host regressions pass. |
| Year 2100 | Pass for Gregorian checks and the production setter through March 1, 2100. |
| Unsigned 2106 | Pass for native software UTC and NTP through the first second beyond unsigned 32-bit Unix time. No filesystem format claim. |
| Extended calendar | Pass for the tested UTC and Gregorian conversions, including 2400 and the year 9999. Physical RTC persistence and every application's extended range remain separate. |
| Monotonic deadline independence | Pass for the six paired native wall steps, with all 18 completions and reaps. TCG periodic clock selection only. |
| Process uptime | Pass for live v6 reads, Tasks Monitor refresh and closure, and host v5/v6 width and formatting fixtures. Native screenshots of extended numeric values remain open. |

The unrelated libc secret-store timeout remains recorded in the prior
milestone. The focused libc run excludes those three tests and passes the
remaining 127. The NTP matrix guests are stopped by the fixture after their
observations; a process exit status of zero from termination is not S5
evidence. TCG selected the existing tick clock and periodic LAPIC event
backend. No KVM or physical timer qualification is inferred.
