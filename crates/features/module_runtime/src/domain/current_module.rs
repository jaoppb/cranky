//! Which module the bar is running right now, for the one thing that cannot be told: a panic hook.
//!
//! The bar runs every module actor on one runtime thread, so the module whose future is being
//! polled is the module a panic on that thread belongs to. [`InModule`] sets it around each poll.

use cranky_primitives::{ModuleId, ModuleKey};
use std::cell::Cell;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

thread_local! {
    static CURRENT: Cell<Option<Arc<CurrentModule>>> = const { Cell::new(None) };
}

/// The module a poll is running: its id and, when it was given one, its site's key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CurrentModule {
    id: ModuleId,
    key: Option<ModuleKey>,
}

impl CurrentModule {
    /// The module `id`, whose site is `key` when known.
    #[must_use]
    pub const fn new(id: ModuleId, key: Option<ModuleKey>) -> Self {
        Self { id, key }
    }

    /// The module's id.
    #[must_use]
    pub const fn id(&self) -> ModuleId {
        self.id
    }

    /// The module's site key, `None` for a module given none.
    #[must_use]
    pub const fn key(&self) -> Option<&ModuleKey> {
        self.key.as_ref()
    }
}

/// The module being polled on this thread, or `None` outside any. Never panics, so a panic hook
/// can call it: a thread-local that is gone or in use gives `None`.
#[must_use]
pub fn current_module() -> Option<CurrentModule> {
    CURRENT
        .try_with(|cell| {
            let current = cell.take();
            let copy = current.as_deref().cloned();
            cell.set(current);
            copy
        })
        .ok()
        .flatten()
}

/// Makes a module the current one until dropped, also when a panic unwinds, then puts back the
/// one it replaced.
struct Guard {
    previous: Option<Arc<CurrentModule>>,
}

impl Guard {
    fn enter(module: &Arc<CurrentModule>) -> Self {
        let previous = CURRENT
            .try_with(|cell| cell.replace(Some(Arc::clone(module))))
            .ok()
            .flatten();
        Self { previous }
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        let previous = self.previous.take();
        let _ = CURRENT.try_with(|cell| cell.set(previous));
    }
}

/// A future whose every poll runs with `module` as the current module.
#[derive(Debug)]
pub struct InModule<F> {
    module: Arc<CurrentModule>,
    inner: Pin<Box<F>>,
}

impl<F: Future> InModule<F> {
    /// `inner`, polled as `module`.
    #[must_use]
    pub fn new(module: CurrentModule, inner: F) -> Self {
        Self {
            module: Arc::new(module),
            inner: Box::pin(inner),
        }
    }
}

impl<F: Future> Future for InModule<F> {
    type Output = F::Output;

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        let this = self.get_mut();
        let _guard = Guard::enter(&this.module);
        this.inner.as_mut().poll(context)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cranky_primitives::BarName;
    use std::panic::{AssertUnwindSafe, catch_unwind};

    fn module(id: u32) -> CurrentModule {
        CurrentModule::new(ModuleId::new(id), None)
    }

    fn seen_id() -> Option<u32> {
        current_module().map(|module| module.id().value())
    }

    /// Pending once, then ready with what it saw each time it ran.
    struct Twice {
        saw: Vec<Option<u32>>,
    }

    impl Future for Twice {
        type Output = Vec<Option<u32>>;

        fn poll(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
            self.saw.push(seen_id());
            context.waker().wake_by_ref();
            (self.saw.len() > 1)
                .then(|| std::mem::take(&mut self.saw))
                .map_or(Poll::Pending, Poll::Ready)
        }
    }

    fn twice() -> Twice {
        Twice { saw: Vec::new() }
    }

    #[test]
    fn test_no_module_is_current_outside_a_poll() {
        assert_eq!(current_module(), None);
    }

    #[test]
    fn test_the_module_is_current_during_each_poll_and_cleared_after() {
        let mut future = InModule::new(module(7), twice());
        let waker = std::task::Waker::noop();
        let mut context = Context::from_waker(waker);

        assert!(Pin::new(&mut future).poll(&mut context).is_pending());
        assert_eq!(seen_id(), None, "cleared when the poll returns pending");
        let Poll::Ready(saw) = Pin::new(&mut future).poll(&mut context) else {
            panic!("expected ready");
        };

        assert_eq!(saw, [Some(7), Some(7)]);
        assert_eq!(seen_id(), None, "cleared when the poll returns ready");
    }

    #[test]
    fn test_the_module_is_cleared_when_the_poll_panics() {
        let mut future = InModule::new(module(3), async { panic!("boom") });
        let waker = std::task::Waker::noop();
        let mut context = Context::from_waker(waker);

        let outcome = catch_unwind(AssertUnwindSafe(|| {
            Pin::new(&mut future).poll(&mut context)
        }));

        assert!(outcome.is_err());
        assert_eq!(seen_id(), None);
    }

    #[test]
    fn test_two_futures_polled_in_turn_never_see_each_other() {
        let mut first = InModule::new(module(1), twice());
        let mut second = InModule::new(module(2), twice());
        let waker = std::task::Waker::noop();
        let mut context = Context::from_waker(waker);

        let _ = Pin::new(&mut first).poll(&mut context);
        let _ = Pin::new(&mut second).poll(&mut context);
        let Poll::Ready(first_saw) = Pin::new(&mut first).poll(&mut context) else {
            panic!("expected ready");
        };
        let Poll::Ready(second_saw) = Pin::new(&mut second).poll(&mut context) else {
            panic!("expected ready");
        };

        assert_eq!(first_saw, [Some(1), Some(1)]);
        assert_eq!(second_saw, [Some(2), Some(2)]);
    }

    #[test]
    fn test_the_key_travels_with_the_id() {
        let key = ModuleKey::from_name(BarName::new("main").unwrap(), "clock");
        let mut future = InModule::new(
            CurrentModule::new(ModuleId::new(4), Some(key.clone())),
            async { current_module() },
        );
        let waker = std::task::Waker::noop();
        let mut context = Context::from_waker(waker);

        let Poll::Ready(seen) = Pin::new(&mut future).poll(&mut context) else {
            panic!("expected ready");
        };

        let seen = seen.unwrap();
        assert_eq!(seen.id(), ModuleId::new(4));
        assert_eq!(seen.key(), Some(&key));
    }
}
