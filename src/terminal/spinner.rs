// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Andrew C.E. Dent <https://github.com/ace-dent>

//! Stderr spinner with a timeout countdown, shared by the CLI and the verbose
//! reporter. Past the timeout it counts the seconds up, so the line shows
//! that Columbo is still running while work in flight concludes.

use std::io::{self, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::terminal;
use crate::terminal::formatting::{
    clear_spinner_line, write_spinner_line, SpinnerStyle, SpinnerTime,
};

const TICK: Duration = Duration::from_secs(1);
const FRAMES: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
/// ASCII frames for legacy consoles that print escapes literally; their fonts
/// usually lack Braille patterns.
const PLAIN_FRAMES: [&str; 4] = ["|", "/", "-", "\\"];

/// The run a spinner reports and the deadline it counts against.
type RunClock = Mutex<(usize, Instant)>;

pub(crate) struct Spinner {
    running: Option<Arc<AtomicBool>>,
    clock: Arc<RunClock>,
    worker: Option<JoinHandle<()>>,
}

impl Spinner {
    pub(crate) fn start(enabled: bool, deadline: Instant) -> Self {
        let clock = Arc::new(Mutex::new((1, deadline)));
        if !enabled || !terminal::stderr_interactive() {
            return Self {
                running: None,
                clock,
                worker: None,
            };
        }

        let running = Arc::new(AtomicBool::new(true));
        let worker_running = Arc::clone(&running);
        let worker_clock = Arc::clone(&clock);
        let (style, frames): (_, &[&str]) = if terminal::stderr_escapes_enabled() {
            let color = terminal::stderr_color_enabled();
            (SpinnerStyle::Ansi { color }, &FRAMES)
        } else {
            (SpinnerStyle::Plain, &PLAIN_FRAMES)
        };
        let worker = thread::Builder::new()
            .spawn(move || {
                let mut frame = 0;
                let mut drawn = None;
                thread::park_timeout(TICK);
                while worker_running.load(Ordering::Relaxed) {
                    let (run, deadline) = *worker_clock
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    let now = Instant::now();
                    let time = SpinnerTime::new(
                        deadline.saturating_duration_since(now),
                        now.saturating_duration_since(deadline),
                    );
                    {
                        let stderr = io::stderr();
                        let mut output = stderr.lock();
                        let previous = drawn.unwrap_or(0);
                        let width = write_spinner_line(
                            &mut output,
                            frames[frame],
                            run,
                            time,
                            style,
                            previous,
                        );
                        let _ = output.flush();
                        // Pad and clear to the widest frame drawn so far.
                        drawn = Some(width.unwrap_or(previous).max(previous));
                    }
                    frame = (frame + 1) % frames.len();
                    thread::park_timeout(TICK);
                }
                if let Some(width) = drawn {
                    let stderr = io::stderr();
                    let mut output = stderr.lock();
                    let _ = clear_spinner_line(&mut output, style, width);
                    let _ = output.flush();
                }
            })
            .ok();
        Self {
            running: worker.as_ref().map(|_| running),
            clock,
            worker,
        }
    }

    /// Count the next `--repeat` run, which has its own allowance, against
    /// `deadline`.
    pub(crate) fn next_run(&self, deadline: Instant) {
        let mut clock = self
            .clock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *clock = (clock.0 + 1, deadline);
    }

    pub(crate) fn stop(&mut self) {
        if let Some(running) = self.running.take() {
            running.store(false, Ordering::Relaxed);
        }
        if let Some(worker) = self.worker.take() {
            worker.thread().unpark();
            let _ = worker.join();
        }
    }
}

impl Drop for Spinner {
    fn drop(&mut self) {
        self.stop();
    }
}
