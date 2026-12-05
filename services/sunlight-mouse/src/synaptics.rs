//! Six-byte Synaptics absolute packets with a three-byte pass-through guest.

#[cfg(test)]
extern crate std;

use crate::ps2::decode_relative_axes;

const TAP_DURATION_MS: u64 = 180;
const TAP_TRAVEL: i16 = 130;
const POSITION_UNITS_PER_PIXEL: i16 = 16;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub dx: i16,
    pub dy: i16,
    pub buttons: u8,
}

struct Contact {
    start_ms: u64,
    start: (i16, i16),
    cursor: (i16, i16),
    tap: bool,
}

#[derive(Default)]
pub struct Clickpad {
    packet: [u8; 6],
    len: usize,
    contact: Option<Contact>,
    pad_button: u8,
    stick_buttons: u8,
}

impl Clickpad {
    pub fn push(&mut self, byte: u8, now_ms: u64) -> [Option<Report>; 2] {
        // Bit 3 is variable on some new-absolute firmware. TrackPoint
        // packets have their own stricter signature in decode().
        if (self.len == 0 && byte & 0xc0 != 0x80) || (self.len == 3 && byte & 0xc0 != 0xc0) {
            self.len = 0;
            self.contact = None;
            if byte & 0xc0 != 0x80 {
                return [None, None];
            }
        }

        self.packet[self.len] = byte;
        self.len += 1;
        if self.len != self.packet.len() {
            return [None, None];
        }
        self.len = 0;
        self.decode(now_ms)
    }

    #[cfg(feature = "input-diagnostics")]
    pub fn trace_state(&self) -> (usize, [u8; 6], u8) {
        (self.len, self.packet, self.buttons())
    }

    fn decode(&mut self, now_ms: u64) -> [Option<Report>; 2] {
        let [first, second, pressure, fourth, fifth, sixth] = self.packet;
        if first & 0xfc == 0x84 && fourth & 0xcc == 0xc4 {
            if second & 0xc8 != 0x08 {
                return [None, None];
            }
            self.stick_buttons = second & 7;
            let (dx, dy) = decode_relative_axes(second, fifth, sixth, true);
            return [
                Some(Report {
                    dx,
                    dy,
                    buttons: self.buttons(),
                }),
                None,
            ];
        }

        let width = ((first & 0x30) >> 2) | ((first & 0x04) >> 1) | ((fourth & 0x04) >> 2);
        // Ignore auxiliary gesture packets interleaved with primary contacts.
        if width == 2 {
            return [None, None];
        }

        let was_pressed = self.pad_button != 0;
        self.pad_button = (first ^ fourth) & 1;
        let mut report = Report {
            buttons: self.buttons(),
            ..Report::default()
        };
        if pressure == 0 {
            let tap = self.contact.take().is_some_and(|contact| {
                contact.tap && now_ms.saturating_sub(contact.start_ms) <= TAP_DURATION_MS
            });
            if tap && !was_pressed && report.buttons & 1 == 0 {
                let press = Report {
                    buttons: report.buttons | 1,
                    ..report
                };
                return [Some(press), Some(report)];
            }
        } else {
            let x = (i16::from(fourth & 0x10) << 8)
                | (i16::from(second & 0x0f) << 8)
                | i16::from(fifth);
            let y = (i16::from(fourth & 0x20) << 7)
                | (i16::from(second & 0xf0) << 4)
                | i16::from(sixth);
            let contact = self.contact.get_or_insert(Contact {
                start_ms: now_ms,
                start: (x, y),
                cursor: (x, y),
                tap: true,
            });
            contact.tap &= !was_pressed
                && report.buttons == 0
                && (4..=11).contains(&width)
                && (x - contact.start.0).abs() <= TAP_TRAVEL
                && (y - contact.start.1).abs() <= TAP_TRAVEL;
            report.dx = (x - contact.cursor.0) / POSITION_UNITS_PER_PIXEL;
            report.dy = (contact.cursor.1 - y) / POSITION_UNITS_PER_PIXEL;
            contact.cursor.0 += report.dx * POSITION_UNITS_PER_PIXEL;
            contact.cursor.1 -= report.dy * POSITION_UNITS_PER_PIXEL;
        }
        [Some(report), None]
    }

    fn buttons(&self) -> u8 {
        self.pad_button | self.stick_buttons
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(pad: &mut Clickpad, packet: [u8; 6], time: u64) -> [Option<Report>; 2] {
        let mut reports = [None, None];
        for byte in packet {
            reports = pad.push(byte, time);
        }
        reports
    }

    #[test]
    fn captured_bytes_replay() {
        let Some(path) = std::env::var_os("SUNLIGHT_SYNAPTICS_CAPTURE") else {
            return;
        };
        let capture = std::fs::read_to_string(path).unwrap();
        let mut pad = Clickpad::default();
        let mut expected_sequence = 1u64;
        let mut previous_time = 0u64;
        for line in capture.lines() {
            let Some((_, fields)) = line.split_once("[SYNAPTICS] RAW ") else {
                continue;
            };
            let mut fields = fields.split_ascii_whitespace();
            let sequence = fields.next().unwrap().parse::<u64>().unwrap();
            let time = fields.next().unwrap().parse::<u64>().unwrap();
            let bytes = fields.next().unwrap();
            assert!(bytes.len() % 2 == 0 && (2..=12).contains(&bytes.len()));
            let expected = [fields.next().unwrap(), fields.next().unwrap()].map(|field| {
                if field == "-" {
                    None
                } else {
                    let mut values = field.split(',');
                    Some(Report {
                        dx: values.next().unwrap().parse().unwrap(),
                        dy: values.next().unwrap().parse().unwrap(),
                        buttons: values.next().unwrap().parse().unwrap(),
                    })
                }
            });
            assert_eq!(sequence, expected_sequence, "capture gap");
            assert!(time >= previous_time);
            let mut reports = [None, None];
            for index in (0..bytes.len()).step_by(2) {
                assert_eq!(reports, [None, None], "early report in sequence {sequence}");
                let byte = u8::from_str_radix(&bytes[index..index + 2], 16).unwrap();
                reports = pad.push(byte, time);
            }
            assert_eq!(reports, expected, "sequence {sequence}");
            expected_sequence += 1;
            previous_time = time;
        }
        assert!(expected_sequence > 1, "capture has no input records");
    }

    #[test]
    fn stationary_press_release_cycles_and_bad_header_recovery() {
        let mut pad = Clickpad::default();
        for time in [10, 100, 200] {
            assert_eq!(
                feed(&mut pad, [0x90, 0x88, 40, 0xc1, 0, 0], time)[0],
                Some(Report {
                    buttons: 1,
                    ..Report::default()
                })
            );
            for byte in [0x90, 0x00, 0x00, 0x00] {
                assert_eq!(pad.push(byte, time + 1), [None, None]);
            }
            assert_eq!(
                feed(&mut pad, [0x90, 0, 0, 0xc0, 0, 0], time + 2),
                [Some(Report::default()), None]
            );
        }
    }

    #[test]
    fn short_stationary_contact_emits_press_and_release() {
        let mut pad = Clickpad::default();
        feed(&mut pad, [0x90, 0x88, 40, 0xc0, 0, 0], 10);
        let result = feed(&mut pad, [0x90, 0, 0, 0xc0, 0, 0], 80);
        assert_eq!(result.map(|report| report.unwrap().buttons), [1, 0]);
    }

    #[test]
    fn relaxed_headers_accept_click_and_tap_with_trackpoint_packets() {
        let mut pad = Clickpad::default();
        let press = feed(&mut pad, [0x98, 0x88, 40, 0xc9, 0, 0], 10);
        assert_eq!(press[0].unwrap().buttons, 1);
        let stick = feed(&mut pad, [0x84, 0x08, 0, 0xc4, 3, 5], 20);
        assert_eq!(
            stick[0],
            Some(Report {
                dx: 3,
                dy: -5,
                buttons: 1
            })
        );
        let release = feed(&mut pad, [0x98, 0, 0, 0xc8, 0, 0], 30);
        assert_eq!(release, [Some(Report::default()), None]);
        feed(&mut pad, [0x98, 0x88, 40, 0xc8, 0, 0], 70);
        let tap = feed(&mut pad, [0x98, 0, 0, 0xc8, 0, 0], 130);
        assert_eq!(tap.map(|report| report.unwrap().buttons), [1, 0]);
    }

    #[test]
    fn movement_or_physical_click_cancels_tap() {
        for (fifth, fourth) in [(160, 0xc0), (0, 0xc1)] {
            let mut pad = Clickpad::default();
            feed(&mut pad, [0x90, 0x88, 40, 0xc0, 0, 0], 10);
            feed(&mut pad, [0x90, 0x88, 40, fourth, fifth, 0], 20);
            let result = feed(&mut pad, [0x90, 0, 0, 0xc0, 0, 0], 80);
            assert_eq!(result, [Some(Report::default()), None]);
        }
    }

    #[test]
    fn stick_motion_and_buttons_survive_interleaved_pad_reports() {
        let mut pad = Clickpad::default();
        let stick = feed(&mut pad, [0x84, 0x0a, 0, 0xc4, 3, 5], 10);
        assert_eq!(
            stick[0],
            Some(Report {
                dx: 3,
                dy: -5,
                buttons: 2
            })
        );
        let pad_report = feed(&mut pad, [0x90, 0x88, 40, 0xc1, 0, 0], 20);
        assert_eq!(pad_report[0].unwrap().buttons, 3);
    }
}
