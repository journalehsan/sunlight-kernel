use core::fmt::{self, Display, Write};

pub const LIMIT: usize = 512;

pub struct Line {
    bytes: [u8; LIMIT],
    used: usize,
}

impl Line {
    pub fn new() -> Self {
        Self {
            bytes: [0; LIMIT],
            used: 0,
        }
    }

    pub fn render(&mut self, args: fmt::Arguments<'_>) -> &[u8] {
        self.used = 0;
        let suffix: &[u8] = if self.write_fmt(args).is_err() {
            b" truncated=1\n"
        } else {
            b"\n"
        };
        let end = self.used + suffix.len();
        self.bytes[self.used..end].copy_from_slice(suffix);
        &self.bytes[..end]
    }
}

impl Write for Line {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        let count = (LIMIT - 16 - self.used).min(text.len());
        self.bytes[self.used..self.used + count].copy_from_slice(&text.as_bytes()[..count]);
        self.used += count;
        if count == text.len() {
            Ok(())
        } else {
            Err(fmt::Error)
        }
    }
}

pub struct Value<T>(pub Option<T>);

impl<T: Display> Display for Value<T> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.0 {
            Some(value) => value.fmt(out),
            None => out.write_str("na"),
        }
    }
}

pub struct Build<'a>(pub &'a [u8; 20]);

impl Display for Build<'_> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        for byte in self.0 {
            write!(out, "{byte:02x}")?;
        }
        Ok(())
    }
}

pub struct Features<'a>(pub &'a str);

impl Display for Features<'_> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0.is_empty() {
            return out.write_str("none");
        }
        for byte in self.0.bytes().take(64) {
            out.write_char(match byte {
                b'a'..=b'z' | b'0'..=b'9' | b'_' | b',' => byte as char,
                _ => '_',
            })?;
        }
        if self.0.len() > 64 {
            out.write_char('~')?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
pub enum Kind {
    Divide,
    InvalidOpcode,
    DoubleFault,
    Protection,
    PageFault,
    Panic,
    Oom,
}

impl Kind {
    pub fn fields(self) -> (&'static str, Option<u8>) {
        match self {
            Self::Divide => ("divide-error", Some(0)),
            Self::InvalidOpcode => ("invalid-opcode", Some(6)),
            Self::DoubleFault => ("double-fault", Some(8)),
            Self::Protection => ("general-protection", Some(13)),
            Self::PageFault => ("page-fault", Some(14)),
            Self::Panic => ("panic", None),
            Self::Oom => ("oom", None),
        }
    }
}

pub struct Report<'a> {
    pub kind: Kind,
    pub build: Build<'a>,
    pub profile: &'static str,
    pub features: Features<'a>,
    pub cpu: Option<usize>,
    pub pid: Option<usize>,
    pub ticks: u64,
    pub online: u64,
    pub source: Option<&'static str>,
    pub event: Option<&'static str>,
    pub boot: Option<&'static str>,
    pub frame: Option<Frame>,
}

pub struct Frame {
    pub rip: u64,
    pub rsp: u64,
    pub cs: u16,
    pub ss: u16,
    pub flags: u64,
    pub error: Option<u64>,
}

impl Display for Report<'_> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (kind, vector) = self.kind.fields();
        write!(
            out,
            "[KCRASH] v=1 kind={} vector={} build={} cpu={} pid={} tick={} online={:#x}",
            kind,
            Value(vector),
            self.build,
            Value(self.cpu),
            Value(self.pid),
            self.ticks,
            self.online
        )?;
        if let Some(frame) = &self.frame {
            write!(
                out,
                " ring={} rip={:#x} rsp={:#x} cs={:#x} ss={:#x} flags={:#x} err=",
                frame.cs & 3,
                frame.rip,
                frame.rsp,
                frame.cs,
                frame.ss,
                frame.flags
            )?;
            match frame.error {
                Some(error) => write!(out, "{error:#x}")?,
                None => out.write_str("na")?,
            }
        } else {
            out.write_str(" ring=na rip=na rsp=na cs=na ss=na flags=na err=na")?;
        }
        write!(
            out,
            " source={} event={} boot={} profile={} features={}",
            Value(self.source),
            Value(self.event),
            Value(self.boot),
            self.profile,
            self.features
        )
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::{format, string::String, thread, vec::Vec};

    fn sample(kind: Kind) -> Report<'static> {
        Report {
            kind,
            build: Build(&[0xab; 20]),
            profile: "release",
            features: Features("test"),
            cpu: Some(0),
            pid: None,
            ticks: 0,
            online: 3,
            source: None,
            event: None,
            boot: None,
            frame: Some(Frame {
                rip: 1,
                rsp: 2,
                cs: 8,
                ss: 0,
                flags: 2,
                error: Some(0),
            }),
        }
    }

    #[test]
    fn distinguishes_absent_from_zero() {
        let report = sample(Kind::Protection);
        assert_eq!(Line::new().render(format_args!("{report}")),
            b"[KCRASH] v=1 kind=general-protection vector=13 build=abababababababababababababababababababab cpu=0 pid=na tick=0 online=0x3 ring=0 rip=0x1 rsp=0x2 cs=0x8 ss=0x0 flags=0x2 err=0x0 source=na event=na boot=na profile=release features=test\n");
    }

    #[test]
    fn preserves_vector_and_category() {
        for (kind, expected) in [
            (Kind::Divide, "divide-error vector=0"),
            (Kind::InvalidOpcode, "invalid-opcode vector=6"),
            (Kind::DoubleFault, "double-fault vector=8"),
            (Kind::Protection, "general-protection vector=13"),
            (Kind::PageFault, "page-fault vector=14"),
            (Kind::Panic, "panic vector=na"),
            (Kind::Oom, "oom vector=na"),
        ] {
            let mut report = sample(kind);
            if kind.fields().1.is_none() {
                report.frame = None;
            }
            let text = format!("{report}");
            assert!(text.contains(expected));
            assert_eq!(text.contains("rip=na"), report.frame.is_none());
        }
    }

    #[test]
    fn caps_feature_names_and_rejects_line_injection() {
        let value = "a\n ".repeat(100);
        let field = format!("{}", Features(&value));
        assert_eq!(field.len(), 65);
        assert!(field.ends_with('~') && !field.contains([' ', '\n']));
        assert_eq!(format!("{}", Features("")), "none");
    }

    #[test]
    fn marks_truncation_and_reuses_storage() {
        let mut line = Line::new();
        let bytes = line.render(format_args!("prefix {}", "x".repeat(LIMIT * 2)));
        assert!(bytes.starts_with(b"prefix ") && bytes.ends_with(b" truncated=1\n"));
        assert!(bytes.len() <= LIMIT);
        assert_eq!(line.render(format_args!("ok")), b"ok\n");
    }

    #[test]
    fn concurrent_records_keep_build_and_cpu_paired() {
        let threads: Vec<_> = (0..8)
            .map(|cpu| {
                thread::spawn(move || {
                    let id = [cpu as u8; 20];
                    let mut report = sample(Kind::InvalidOpcode);
                    report.cpu = Some(cpu);
                    report.build = Build(&id);
                    String::from_utf8(Line::new().render(format_args!("{report}")).to_vec())
                        .unwrap()
                })
            })
            .collect();
        for (cpu, handle) in threads.into_iter().enumerate() {
            let line = handle.join().unwrap();
            assert_eq!(line.lines().count(), 1);
            assert!(line.contains(&format!(
                "build={} cpu={cpu} ",
                format!("{cpu:02x}").repeat(20)
            )));
        }
    }
}
