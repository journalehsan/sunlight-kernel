# SUNLIGHT-TIME-Y2038-01

This milestone preserves the clock and filesystem formats. Its host results are
recorded in `target/time-y2038-01/`; the accompanying JSON is the qualification
ledger. Native desktop and real-network synchronization are separate gates.

## Representation inventory

| Path | Representation and boundary |
| --- | --- |
| Kernel wall and monotonic | `kernel/src/arch/x86_64/rtc.rs` uses a validated RTC-derived `u64` Unix-second base and tick baseline. `kernel/src/timekeeping.rs` uses `u64` ticks and saturating nanosecond conversion. Wall steps rebase wall time only. |
| RTC calendar | `rtc_codec.rs` validates Gregorian dates from 1970 through 9999; the optional ACPI century register avoids the two-digit 1970 pivot. CMOS calendar validity does not prove accuracy. |
| Native and Linux clocks | Native `sys_clock_gettime` and Linux compatibility `sys_linux_clock_gettime` return two 64-bit fields; `sunlight-libc` uses signed 64-bit seconds and nanoseconds in its LP64 `Timespec`. Monotonic nanosecond counters have a separate finite `u64` range. |
| Timezone | `sunlight-tz` uses `u64` Unix seconds and a `u16` civil year; `decompose` does not reject out-of-range years and can wrap above 65535. Do not interpret the integer input range as a supported calendar range. |
| NTP | RFC 5905 wire seconds and fraction remain `u32` each. The client uses checked `i128` era arithmetic and `u64` Unix seconds/milliseconds; it has millisecond exchange precision. |
| Sysinfo | System uptime is already `u64` in IPC, libc, and telemetry. |
| Process telemetry | Version 5 shared metrics have a saturated `u32` uptime. Version 6 appends 64 `u64` uptimes after the 16,232-byte v5 prefix. `ProcessRecordV1.uptime` already is `u64`. The version-aware reader falls back to v5 and Tasks Monitor uses the full-width value. Old readers retain the saturated field. The kernel mapping grows from four to five pages; older offsets remain unchanged. |
| SunFS | Revision-2 `DiskTime` stores little-endian signed `i64` seconds and `u32` nanoseconds, with four reserved bytes; serialization is unchanged. Codec representability does not establish mounted VFS or user API support for negative/far-future dates. |
| FAT | Packed FAT dates cover 1980–2107, with two-second resolution. Encoder returns `None` outside that range; invalid on-disk values decode to zero. Existing callers decide how to handle `None`. |

The administrative wall-clock setter separately accepts only 2000-01-01
through 2100-01-01 UTC inclusive. Thus a 64-bit storage field does not imply
that NTP can set dates after that boundary. Existing timezone DST rules include
month-range approximations; these tests do not establish historical tzdb accuracy.

## NTP era and reference policy

The wire value is unfolded to the candidate closest to the local send-time
reference, using fixed-point distance across eras. An exact half-era tie is
rejected. The 2^32-second period gives an approximately 68-year maximum
unambiguous reference error. Zero seconds with a nonzero fraction is valid;
the all-zero 64-bit timestamp is protocol-unspecified and is rejected. At the
exact 2036 rollover second the all-zero whole-second timestamp cannot be used
as an NTP timestamp; nonzero fractions within that second remain representable.
Fractions are truncated to nanoseconds and then milliseconds; converting
milliseconds to wire fraction also truncates. No rounding carries into another
second.

The reference is the existing kernel wall time: after successful synchronization
it is the stepped wall clock; initially it is the advancing, structurally
validated boot RTC. The kernel returns an unavailable sentinel if RTC setup
failed, and timed rejects that sentinel and zero rather than fabricating a
reference. There is no inspected persisted trusted synchronization state or
independent build-time clock with a demonstrated validity lifetime; neither is
invented as a fallback. The current RTC validation checks encoding and calendar
correctness, not absolute accuracy or authenticity. A plausible but incorrect
RTC may select an incorrect era; NTP's repeating wire values cannot detect an
error of a whole era. The existing ten-year absolute offset bound prevents a
century-scale step *relative to the local clock*, but cannot detect a server
timestamp aliased onto a wrong RTC era. Pool NTP is unauthenticated. Therefore
unconditional era correctness and recovery from a wrong-era RTC are not
qualified; an independent trusted and fresh reference would be needed.

Response identity, mode/version, leap indicator, stratum, delay, offset,
sample agreement and forced-step policies remain in place. The local request's
millisecond fraction continues to use the existing monotonic-derived token,
not a measured wall-clock fraction. Arithmetic overflow and reversed local
monotonic intervals now fail instead of saturating.

## Evidence and limitations

Offline NTP fixtures use independently generated Unix and wire constants for
1970, 2000, 2026, both sides of the 2036 era transition, 2038, 2040, 2100 and
2106, plus a second later era, tie, missing reference, fractions, malformed
responses and overflow. RTC and timezone fixtures cover Gregorian 2000, 2036,
2100, 2200 and 2400 and the 2038, 2106 and signed-nanosecond 2262 boundaries.
The SunFS codec round-trips signed extremes, negative, post-2038, post-2106 and
post-2262 values; FAT tests its range endpoints and invalid dates.

The ordinary release kernel, timed, and Tasks Monitor build successfully. Two
disposable BIOS/TCG guests booted the final release image with networking
disabled and RTC bases of 2026-12-19 00:00:00 and 2036-02-07 06:28:14 UTC.
The RTC was read at 2026-12-19 00:00:32 and 2036-02-07 06:28:50 respectively;
both reached Phase 3.0, started the display, timezone and timed services, and
reported NICED's read-only telemetry mapping. Both runs ended by the planned
50-second timeout. The second guest did not observe the rollover while running:
boot reached RTC initialization after it. These logs do not demonstrate a
visible clock, calendar or Tasks Monitor, a version 6 uptime read, a native
clock syscall, wall-step/deadline behavior, or NTP exchange. No host clock was
changed. TCG selected the existing tick-based clock fallback.

The previously incomplete libc test execution was investigated separately:
the 12 timing tests and 127 tests excluding `secret_store` pass; the isolated
three-test secret-store run times out on the first test. Its validation calls
native `getuid`/`getgid` through raw Sunlight syscall numbers on a Linux host,
which is not an injected host backend; that is a plausible cause, not a traced
diagnosis. The full libc suite is not a pass. `tools/test-time-proof.sh` also
fails to link its standalone libc proof because it does not supply
`sunlight_ipc`; the RTC and timekeeping proofs were compiled and run separately.

## Decisions

- NTP 2036: **conditional host conversion pass; end-to-end qualification open**. Requires a reference within half an era and an available RTC-derived wall clock; guest NTP synchronization remains unverified.
- Unix Y2038: **host ABI/calendar regression pass; native end-to-end open**.
- Unsigned 2106: **host conversion pass; wall-clock setter and native end-to-end not qualified**, including the existing 2100 administrative limit.
- Gregorian leap years: **host conversion pass** for the listed dates, not a guarantee for every UI or timezone rule.
- Process uptime: **host v5/v6 compatibility pass; native display and five-page mapping qualification open**.
- Filesystem timestamps: **SunFS codec and FAT host pass; mounted application paths open**. No on-disk migration was made.

Changed implementation and regression files are `services/timed/src/ntp.rs`,
`services/timed/src/main.rs`, `kernel/src/telemetry.rs`,
`sunlight-telemetry/src/lib.rs`, `services/sunlight-tasks/src/main.rs`,
`kernel/src/arch/x86_64/rtc_codec.rs`, `sunlight-tz/src/offset.rs`,
`sunlight-sunfs/tests/codecs.rs`, and `sunlight-fat/src/fat/timestamp.rs`.
