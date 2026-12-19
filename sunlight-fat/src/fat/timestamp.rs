const DAY: u64 = 86_400;
const NS: u64 = 1_000_000_000;
const EPOCH_1980: u64 = 315_532_800;

fn month_days(year: u16) -> [u64; 12] {
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    [31, 28 + u64::from(leap), 31, 30, 31, 30, 31, 31, 30, 31, 30, 31]
}

pub(super) fn encode(ns: u64) -> Option<[u8; 4]> {
    let elapsed = (ns / NS).checked_sub(EPOCH_1980)?;
    let mut days = elapsed / DAY;
    let seconds = elapsed % DAY;
    for year in 1980..=2107 {
        for (month, length) in month_days(year).into_iter().enumerate() {
            if days >= length {
                days -= length;
                continue;
            }
            let date = ((year - 1980) << 9) | (((month + 1) as u16) << 5) | (days as u16 + 1);
            let time = ((seconds / 3600) << 11) | ((seconds / 60 % 60) << 5) | (seconds % 60 / 2);
            let [time_low, time_high] = (time as u16).to_le_bytes();
            let [date_low, date_high] = date.to_le_bytes();
            return Some([time_low, time_high, date_low, date_high]);
        }
    }
    None
}

pub(super) fn decode([time_low, time_high, date_low, date_high]: [u8; 4]) -> u64 {
    let date = u16::from_le_bytes([date_low, date_high]);
    let time = u64::from(u16::from_le_bytes([time_low, time_high]));
    let year = 1980 + (date >> 9);
    let month = usize::from((date >> 5) & 15);
    let day = u64::from(date & 31);
    let lengths = month_days(year);
    let hour = time >> 11;
    let minute = (time >> 5) & 63;
    let second = (time & 31) * 2;
    if !(1..=12).contains(&month) || day == 0 || day > lengths[month - 1]
        || hour > 23 || minute > 59 || second > 59
    {
        return 0;
    }
    let years: u64 = (1980..year).flat_map(month_days).sum();
    let months: u64 = lengths[..month - 1].iter().sum();
    (EPOCH_1980 + (years + months + day - 1) * DAY + hour * 3600 + minute * 60 + second) * NS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fat_clock_rounds_down_and_validates_calendar() {
        for seconds in [EPOCH_1980, 951_782_400, 1_796_083_200, 4_354_819_198] {
            let encoded = encode((seconds + 1) * NS + 999_999_999).unwrap();
            assert_eq!(decode(encoded), seconds * NS);
        }
        assert_eq!(encode(0), None);
        assert_eq!(decode([0; 4]), 0);
        assert_eq!(decode([0, 0, 0x5d, 0xf0]), 0); // 2100-02-29
        assert_eq!(encode((EPOCH_1980 - 1) * NS), None);
        assert_eq!(encode(4_354_819_200 * NS), None);
        assert_eq!(encode(u64::MAX), None);
    }
}
