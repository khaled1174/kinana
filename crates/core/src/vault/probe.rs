//! Test builds only: what the current thread read of a vault, and a step to
//! take in the middle of a pass.
use std::{
    cell::{Cell, RefCell},
    ffi::{OsStr, OsString},
};

type Step = (String, Box<dyn FnOnce()>);
type Swaps = Vec<(usize, Box<dyn FnOnce()>)>;

thread_local! {
    static SKILLS: Cell<usize> = const { Cell::new(0) };
    static CALLS: Cell<usize> = const { Cell::new(0) };
    static OPENED: RefCell<Vec<OsString>> = const { RefCell::new(Vec::new()) };
    static SWAPS: RefCell<Swaps> = const { RefCell::new(Vec::new()) };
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

/// One look at a path component or at a name in a folder, or one open
/// relative to a folder.
pub(crate) fn call() {
    let now = CALLS.get();
    CALLS.set(now + 1);
    let due = SWAPS.with_borrow_mut(|swaps| {
        swaps
            .extract_if(.., |(at, _)| *at == now)
            .collect::<Vec<_>>()
    });
    for (_, swap) in due {
        swap();
    }
}

/// `name` is about to be opened relative to a folder.
pub(crate) fn open(name: &OsStr) {
    OPENED.with_borrow_mut(|opened| opened.push(name.into()));
    call();
}

/// The names `read` opened relative to a folder, in order.
pub(crate) fn opened<T>(read: impl FnOnce() -> T) -> (T, Vec<OsString>) {
    OPENED.take();
    let result = read();
    (result, OPENED.take())
}

/// `swap` runs once, just before the call that comes after `calls` others.
pub(crate) fn before_call(calls: usize, swap: impl FnOnce() + 'static) {
    SWAPS.with_borrow_mut(|swaps| swaps.push((CALLS.get() + calls, Box::new(swap))));
}

/// Forget the swaps whose call never came.
pub(crate) fn no_more_swaps() {
    SWAPS.take();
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
