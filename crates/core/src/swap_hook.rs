//! Tests only: a named point between the check of a path and its opening
//! (independent review, verification of ab2ab08; owner 2026-11-28). A test
//! sets a closure for its own thread, which can swap the path for a
//! symbolic link at that exact moment, every time; the reading code calls
//! [`reached`] there. Outside tests nothing of this is compiled.
use std::cell::RefCell;

type Hook = Box<dyn FnMut(&str)>;

thread_local! {
    static HOOK: RefCell<Option<Hook>> = const { RefCell::new(None) };
}

/// Run `hook` at every point this thread reaches, until [`clear`].
pub(crate) fn set(hook: impl FnMut(&str) + 'static) {
    HOOK.with(|slot| *slot.borrow_mut() = Some(Box::new(hook)));
}

pub(crate) fn clear() {
    HOOK.with(|slot| *slot.borrow_mut() = None);
}

/// Called by the reading code at `point`.
pub(crate) fn reached(point: &str) {
    HOOK.with(|slot| {
        if let Some(hook) = slot.borrow_mut().as_mut() {
            hook(point);
        }
    });
}
