//! Test builds only: what the current thread read of a vault.
use std::cell::Cell;

thread_local! {
    static SKILLS: Cell<usize> = const { Cell::new(0) };
}

/// One skill read in a pass over the whole vault.
pub(crate) fn skill() {
    SKILLS.set(SKILLS.get() + 1);
}

/// The skills `read` read, counted once for each time.
pub(crate) fn skills_read<T>(read: impl FnOnce() -> T) -> (T, usize) {
    let before = SKILLS.get();
    let result = read();
    (result, SKILLS.get() - before)
}
