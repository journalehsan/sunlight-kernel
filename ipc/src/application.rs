//! Built-in launcher labels. These values alone assert no provenance or rights.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Application {
    Files,
    Calculator,
}

impl Application {
    pub const fn id(self) -> &'static str {
        match self {
            Self::Files => "files",
            Self::Calculator => "calculator",
        }
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Files => "Files",
            Self::Calculator => "Calculator",
        }
    }
}
