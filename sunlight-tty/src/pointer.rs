//! Button snapshots for the i8042 AUX stream and the USB mouse service.

#[derive(Clone, Copy)]
pub enum Source {
    Aux,
    Usb,
}

#[derive(Default)]
pub struct PointerButtons {
    aux: u8,
    usb: u8,
}

impl PointerButtons {
    pub fn logical(&self) -> u8 {
        self.aux | self.usb
    }

    pub fn update(&mut self, source: Source, buttons: u8) -> u8 {
        match source {
            Source::Aux => self.aux = buttons,
            Source::Usb => self.usb = buttons,
        }
        self.logical()
    }
}

#[cfg(test)]
mod tests {
    use super::{PointerButtons, Source::*};

    #[test]
    fn each_source_can_click_independently() {
        for source in [Aux, Usb] {
            let mut buttons = PointerButtons::default();
            for pressed in [1, 2, 4, 1] {
                assert_eq!(buttons.update(source, pressed), pressed);
                assert_eq!(buttons.update(source, 0), 0);
            }
        }
    }

    #[test]
    fn release_is_aggregated_across_interleaved_sources() {
        let mut buttons = PointerButtons::default();
        for (source, snapshot, logical) in [
            (Usb, 1, 1),
            (Aux, 0, 1),
            (Aux, 3, 3),
            (Usb, 0, 3),
            (Aux, 2, 2),
            (Aux, 0, 0),
        ] {
            assert_eq!(buttons.update(source, snapshot), logical);
        }
    }

    #[test]
    fn detach_releases_only_usb_and_reconnect_starts_neutral() {
        let mut buttons = PointerButtons::default();
        buttons.update(Aux, 2);
        assert_eq!(buttons.update(Usb, 1), 3);
        assert_eq!(buttons.update(Usb, 0), 2);
        assert_eq!(buttons.update(Usb, 0), 2);
        assert_eq!(buttons.update(Aux, 0), 0);
        assert_eq!(buttons.update(Usb, 1), 1);
        assert_eq!(buttons.update(Usb, 0), 0);
    }
}
