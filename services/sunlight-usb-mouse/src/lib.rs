#![no_std]

#[cfg(test)]
extern crate std;

pub mod hid;
pub mod keyboard;
pub mod lease;
pub mod request_outcome;
pub mod xhci_event;

#[cfg(test)]
mod quarantine_tests;
