//! Test builds only: what the current thread read of a vault, and a step to
//! take in the middle of a pass.
use std::cell::{Cell, RefCell};

type Step = (String, Box<dyn FnOnce()>);

thread_local! {
    static SKILLS: Cell<usize> = const { Cell::new(0) };
    static CALLS: Cell<usize> = const { Cell::new(0) };
    static STEP: RefCell<Option<Step>> = const { RefCell::new(None) };
}

/// The skill `id` is about to be read in a pass over the whole vault.
pub(crate) fn skill(id: &str) {
    SKILLS.set(SKILLS.get() + 1);
    let step = STEP.with_borrow_mut(|step| step.take_if(|(at, _)| at == id));
    if let Some((_, step)) = step {
        step();
    }
}

/// One look at a path component, or one open relative to a folder.
pub(crate) fn call() {
    CALLS.set(CALLS.get() + 1);
}

/// `step` runs once, just before the next pass reads the skill `id`.
pub(crate) fn before(id: &str, step: impl FnOnce() + 'static) {
    STEP.set(Some((id.into(), Box::new(step))));
}

/// The skills `read` read, counted once for each time.
pub(crate) fn skills_read<T>(read: impl FnOnce() -> T) -> (T, usize) {
    let before = SKILLS.get();
    let result = read();
    (result, SKILLS.get() - before)
}

/// The path looks and folder-relative opens `read` made.
pub(crate) fn calls<T>(read: impl FnOnce() -> T) -> (T, usize) {
    let before = CALLS.get();
    let result = read();
    (result, CALLS.get() - before)
}
