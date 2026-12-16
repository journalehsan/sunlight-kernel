//! Descriptive image provenance only. Never a service role or a credential.
use sunlight_ipc::{application::Application, vfs_rpc::lifecycle::Caller};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ApplicationInstance {
    pub(crate) app: Application,
    pub(crate) caller: Caller,
}

impl ApplicationInstance {
    // Match the loader's actual input, including slice length. A mutable
    // acquisition with the same contents has different provenance.
    fn loaded(
        caller: Caller,
        native: bool,
        bytes: &[u8],
        files: &[u8],
        calculator: &[u8],
    ) -> Option<Self> {
        if !native
            || bytes.is_empty()
            || caller.pid == 0
            || caller.incarnation == 0
            || caller.address_space_generation == 0
        {
            return None;
        }
        let app = match (
            core::ptr::eq(bytes, files),
            core::ptr::eq(bytes, calculator),
        ) {
            (true, false) => Application::Files,
            (false, true) => Application::Calculator,
            _ => return None,
        };
        Some(Self { app, caller })
    }

    fn observe(self, current: Caller, live: bool) -> Option<Self> {
        (live && self.caller == current).then_some(self)
    }

    #[cfg(not(test))]
    fn trace(self, event: &str) {
        if cfg!(debug_assertions) && option_env!("SUNLIGHT_APP_OBSERVE") == Some("1") {
            crate::serial_println!(
                "[APP-IMAGE] event={} app={} label={} pid={} incarnation={} vm={}",
                event,
                self.app.id(),
                self.app.display_name(),
                self.caller.pid,
                self.caller.incarnation,
                self.caller.address_space_generation
            );
        }
    }
}

#[cfg(not(test))]
impl super::Process {
    // Called only at successful image commit. Failed exec keeps the old binding.
    pub(super) fn commit_application_image(&mut self, bytes: &[u8], replacement: bool) {
        self.retire_application_image();
        self.application_instance = ApplicationInstance::loaded(
            crate::ipc::vfs_process_identity(self),
            !self.is_linux_compat(),
            bytes,
            crate::SUNLIGHT_FILES_ELF_BYTES,
            crate::SUNLIGHT_CALCULATOR_ELF_BYTES,
        );
        if replacement {
            self.trace_application_image("exec");
        }
    }

    /// Sample only the retained task under scheduler serialization. Do not
    /// substitute a parent, descriptor owner or another task sharing the VM.
    pub(crate) fn observed_application(&self) -> Option<ApplicationInstance> {
        self.application_instance?.observe(
            crate::ipc::vfs_process_identity(self),
            self.process_lifetime_live(),
        )
    }

    pub(crate) fn trace_application_image(&self, event: &str) {
        if let Some(instance) = self.observed_application() {
            instance.trace(event);
        }
    }

    pub(crate) fn retire_application_image(&mut self) {
        if let Some(instance) = self.application_instance.take() {
            instance.trace("retire");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    static FILES: &[u8] = b"files image";
    static CALC: &[u8] = b"calculator image";
    const FIRST: Caller = Caller {
        pid: 7,
        incarnation: 21,
        address_space_generation: 35,
    };

    fn launch(caller: Caller, bytes: &[u8]) -> Option<ApplicationInstance> {
        ApplicationInstance::loaded(caller, true, bytes, FILES, CALC)
    }

    #[test]
    fn embedded_launches_are_independent() {
        let peer = Caller {
            pid: 8,
            incarnation: 22,
            address_space_generation: 36,
        };
        let first = launch(FIRST, FILES).unwrap();
        let second = launch(peer, FILES).unwrap();
        assert_eq!(first.observe(FIRST, true).unwrap().app.id(), "files");
        assert_ne!(first, second);
        assert_eq!(first.observe(peer, true), None);
        assert_eq!(second.observe(FIRST, true), None);
        assert_eq!(launch(peer, CALC).unwrap().app.display_name(), "Calculator");
    }

    #[test]
    fn exit_restart_and_exec_invalidate_old_observations() {
        let old = launch(FIRST, FILES).unwrap();
        assert_eq!(old.observe(FIRST, false), None);
        for next in [
            Caller {
                incarnation: 22,
                ..FIRST
            },
            Caller {
                address_space_generation: 36,
                ..FIRST
            },
            Caller { pid: 8, ..FIRST },
        ] {
            assert_eq!(old.observe(next, true), None);
            let fresh = launch(next, FILES).unwrap();
            assert_ne!(fresh, old);
            assert_eq!(fresh.observe(next, true), Some(fresh));
        }
    }

    #[test]
    fn labels_copies_unknown_and_compat_images_cannot_claim_identity() {
        for bytes in [
            b"files".as_slice(),
            b"/bin/calculator",
            b"sh",
            &FILES[..4],
            &FILES.to_vec(),
        ] {
            assert_eq!(launch(FIRST, bytes), None);
        }
        assert_eq!(
            ApplicationInstance::loaded(FIRST, false, FILES, FILES, CALC),
            None
        );
        assert_eq!(
            ApplicationInstance::loaded(FIRST, true, FILES, FILES, FILES),
            None
        );
        assert_eq!(
            launch(
                Caller {
                    incarnation: 0,
                    ..FIRST
                },
                FILES
            ),
            None
        );
    }
}
