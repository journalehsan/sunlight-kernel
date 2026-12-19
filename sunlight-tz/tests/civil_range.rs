#[allow(dead_code)]
#[path = "../../kernel/src/arch/x86_64/rtc_codec.rs"]
mod rtc_codec;

use rtc_codec::{unix_seconds, RtcDateTime};
use sunlight_tz::offset::decompose;
use sunlight_tz::{decode_local_time, encode_local_time, local_now, tz_by_id, weekday_iso};

#[test]
fn rtc_seconds_and_timezone_wire_round_trip() {
    let utc = tz_by_id("Etc/UTC").or_else(|| tz_by_id("UTC")).unwrap();
    for (year, month, day, hour, minute, second, expected) in [
        (2000, 2, 29, 0, 0, 0, 951_782_400),
        (2036, 2, 29, 0, 0, 0, 2_087_856_000),
        (2038, 1, 19, 3, 14, 7, 2_147_483_647),
        (2038, 1, 19, 3, 14, 8, 2_147_483_648),
        (2106, 2, 7, 6, 28, 15, 4_294_967_295),
        (2106, 2, 7, 6, 28, 16, 4_294_967_296),
        (2262, 4, 11, 23, 47, 16, 9_223_372_036),
        (2262, 4, 11, 23, 47, 17, 9_223_372_037),
        (2400, 2, 29, 0, 0, 0, 13_574_563_200),
        (9999, 12, 31, 23, 59, 59, 253_402_300_799),
    ] {
        let date = RtcDateTime {
            year,
            month,
            day,
            hour,
            minute,
            second,
        };
        assert_eq!(unix_seconds(date), Ok(expected));
        assert_eq!(
            decompose(expected),
            Some((year, month, day, hour, minute, second))
        );
        let local = local_now(expected, utc).unwrap();
        let wire = encode_local_time(&local, weekday_iso(year.into(), month, day));
        let decoded = decode_local_time(&wire[..4]).unwrap();
        assert_eq!(
            unix_seconds(RtcDateTime {
                year: decoded.year,
                month: decoded.month,
                day: decoded.day,
                hour: decoded.hour,
                minute: decoded.minute,
                second: decoded.second,
            }),
            Ok(expected)
        );
    }
}
