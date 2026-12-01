//! Parts of private scratch directory names. Creation is exclusive and retries
//! on `AlreadyExists`, so uniqueness never depends on these values.
//!
//! Test builds with `test-fixed-scratch-names` use fixed values, so a synthetic
//! session renders the same paths on every run (owner decision 2026-11-27,
//! Mac parity gallery). Signed builds keep the process id and the clock.

pub(crate) fn process_tag() -> u32 {
    if cfg!(feature = "test-fixed-scratch-names") {
        0
    } else {
        std::process::id()
    }
}

pub(crate) fn clock_tag(nanos: u128) -> u128 {
    if cfg!(feature = "test-fixed-scratch-names") {
        0
    } else {
        nanos
    }
}
