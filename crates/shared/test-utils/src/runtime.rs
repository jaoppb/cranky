//! Running an async test body to completion.

/// Runs an async test body to completion on a single-threaded tokio runtime
/// with every driver enabled, which is what `#[tokio::test]` set up.
///
/// # Panics
///
/// Panics if the runtime cannot be built.
pub fn block_on<F: Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("the test runtime must build")
        .block_on(future)
}
