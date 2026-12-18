//! Stops an engine search when the player presses Ctrl-C in the terminal UI.
//!
//! The terminal UI uses raw mode, so Ctrl-C is a key event and not a signal. A thread reads the
//! key events during the search. The engine itself does not read the terminal, so other front
//! ends (UCI, the web UI) can search without this thread.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use std::{io, thread};

use crossterm::event::{self, Event, KeyCode, KeyModifiers};

/// How often the thread checks for a key event and for the end of the work.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// Runs `work`. If the player presses Ctrl-C before `work` ends, sets `stop`. Returns the result
/// of `work`, and true if the player pressed Ctrl-C.
pub(super) fn stop_on_ctrl_c<T>(stop: &AtomicBool, work: impl FnOnce() -> T) -> (T, bool) {
    let done = AtomicBool::new(false);
    let pressed = AtomicBool::new(false);
    let result = thread::scope(|scope| {
        scope.spawn(|| {
            while !done.load(Ordering::Relaxed) {
                match next_key_is_ctrl_c() {
                    Ok(false) => {}
                    Ok(true) => {
                        pressed.store(true, Ordering::Relaxed);
                        stop.store(true, Ordering::Relaxed);
                        return;
                    }
                    // There is no terminal to read, so the player cannot press Ctrl-C.
                    Err(_) => return,
                }
            }
        });
        // If `work` panics, the guard still stops the thread, so the scope can end.
        let _guard = SetOnDrop(&done);
        work()
    });
    (result, pressed.load(Ordering::Relaxed))
}

/// Waits up to `POLL_INTERVAL` for an event. Returns true if the event is Ctrl-C.
fn next_key_is_ctrl_c() -> io::Result<bool> {
    if !event::poll(POLL_INTERVAL)? {
        return Ok(false);
    }
    Ok(matches!(
        event::read()?,
        Event::Key(key)
            if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL)
    ))
}

/// Sets the flag when it goes out of scope.
struct SetOnDrop<'a>(&'a AtomicBool);

impl Drop for SetOnDrop<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_returns_the_result_of_the_work() {
        let stop = AtomicBool::new(false);
        let (result, interrupted) = stop_on_ctrl_c(&stop, || 42);
        assert_eq!(result, 42);
        assert!(!interrupted);
        assert!(!stop.load(Ordering::Relaxed));
    }
}
