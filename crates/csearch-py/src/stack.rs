use std::panic::resume_unwind;
use std::thread;

/// Stack size for the recursive pipeline stages; the memory is only committed as it is used.
const STACK_BYTES: usize = 1 << 30;

/// Runs `work` on a thread with a large stack, re-raising its panic here if it panics.
pub fn on_large_stack<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    let handle = thread::Builder::new()
        .stack_size(STACK_BYTES)
        .spawn(work)
        .expect("could not start the pipeline thread");
    handle.join().unwrap_or_else(|payload| resume_unwind(payload))
}
