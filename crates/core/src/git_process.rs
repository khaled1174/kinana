//! Runs one Git process that must not keep Kinana waiting for ever: on a dead
//! network folder, a FIFO in place of a file, or a helper that hangs.
//!
//! The limit is on silence, not on the whole run, so a long history that is
//! still being read is never cut off. The pipes are read by threads of their
//! own: whoever holds the other end, the caller stops waiting on time.
use std::io::{Read, Write};
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::sync::{Mutex, MutexGuard, mpsc};
use std::time::Duration;

/// Why there is no answer. The process was ended in every case.
#[derive(Debug)]
pub(crate) enum Unanswered {
    /// Nothing was written, and nothing ended, for the whole limit.
    Silent,
    /// Another thread called [`Running::stop`].
    Stopped,
    Failed(std::io::Error),
}

enum Event {
    Bytes(usize, Vec<u8>),
    End(std::io::Result<()>),
    Stop,
}

/// Lets another thread end the Git process one thread waits for, and every
/// later one of that thread.
#[derive(Default)]
pub(crate) struct Running(Mutex<RunningState>);
#[derive(Default)]
struct RunningState {
    stopped: bool,
    waiting: Option<mpsc::Sender<Event>>,
}

impl Running {
    fn state(&self) -> MutexGuard<'_, RunningState> {
        self.0.lock().unwrap_or_else(|error| error.into_inner())
    }

    pub(crate) fn stopped(&self) -> bool {
        self.state().stopped
    }

    /// Only the waiting thread signals its process, so none is signalled
    /// after it was waited for.
    pub(crate) fn stop(&self) {
        let mut state = self.state();
        state.stopped = true;
        if let Some(waiting) = state.waiting.take() {
            let _ = waiting.send(Event::Stop);
        }
    }

    /// `Command::output` with `input`, ended after `silence` without a sign of
    /// life. Standard error is read only when `command` pipes it.
    pub(crate) fn output(
        &self,
        command: &mut Command,
        input: Option<String>,
        silence: Duration,
    ) -> Result<Output, Unanswered> {
        let (sender, events) = mpsc::channel();
        {
            let mut state = self.state();
            if state.stopped {
                return Err(Unanswered::Stopped);
            }
            state.waiting = Some(sender.clone());
        }
        if input.is_some() {
            command.stdin(Stdio::piped());
        }
        // Started in turn with the others: a Git that inherited another one's
        // pipe would make that one look silent too.
        let mut child =
            crate::sources::spawn(command.stdout(Stdio::piped())).map_err(Unanswered::Failed)?;
        let waited_for = answer(&mut child, input, silence, &sender, &events);
        self.state().waiting = None;
        waited_for.unwrap_or_else(|unanswered| {
            end(child);
            Err(unanswered)
        })
    }
}

/// The silence is counted in parts, so that a computer or a Kinana that was
/// suspended meanwhile costs one part and not the whole limit.
const PARTS: u32 = 10;

/// The outer error means that the child was not waited for, so it must still be
/// ended. After the inner one its process ID may be another process's.
fn answer(
    child: &mut Child,
    input: Option<String>,
    silence: Duration,
    sender: &mpsc::Sender<Event>,
    events: &mpsc::Receiver<Event>,
) -> Result<Result<Output, Unanswered>, Unanswered> {
    let mut open = 0;
    let mut start = |work: Box<dyn FnOnce(mpsc::Sender<Event>) + Send>| {
        let sender = sender.clone();
        open += 1;
        std::thread::Builder::new()
            .spawn(move || work(sender))
            .map(|_| ())
            .map_err(Unanswered::Failed)
    };
    if let (Some(input), Some(mut stdin)) = (input, child.stdin.take()) {
        // Git answers while it still reads its input.
        start(Box::new(move |sender| {
            let written = stdin.write_all(input.as_bytes());
            drop(stdin);
            let _ = sender.send(Event::End(written));
        }))?;
    }
    if let Some(stdout) = child.stdout.take() {
        start(Box::new(move |sender| forward(stdout, 0, &sender)))?;
    }
    if let Some(stderr) = child.stderr.take() {
        start(Box::new(move |sender| forward(stderr, 1, &sender)))?;
    }
    let mut bytes = [Vec::new(), Vec::new()];
    let mut failure = None;
    let mut quiet = Duration::ZERO;
    let mut pause = FIRST_PAUSE;
    loop {
        if open == 0 {
            match child.try_wait() {
                Ok(None) => {}
                Ok(Some(status)) => {
                    let [stdout, stderr] = bytes;
                    return Ok(finished(status, stdout, stderr, failure));
                }
                // The system knows no such child any more.
                Err(error) => return Ok(Err(Unanswered::Failed(error))),
            }
        }
        // With its pipes closed only the exit is missing, normally within
        // microseconds.
        let wait = if open == 0 { pause } else { silence / PARTS };
        match events.recv_timeout(wait) {
            Ok(Event::Bytes(pipe, more)) => {
                bytes[pipe].extend_from_slice(&more);
                quiet = Duration::ZERO;
            }
            Ok(Event::End(result)) => {
                failure = failure.or(result.err());
                open -= 1;
                quiet = Duration::ZERO;
            }
            Ok(Event::Stop) => return Err(Unanswered::Stopped),
            Err(_) => {
                quiet += wait;
                if quiet >= silence {
                    return Err(Unanswered::Silent);
                }
                if open == 0 {
                    pause = next_pause(quiet);
                }
            }
        }
    }
}

/// A Git that failed says why itself; a pipe that broke then is only a result.
fn finished(
    status: ExitStatus,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    failure: Option<std::io::Error>,
) -> Result<Output, Unanswered> {
    match failure {
        Some(error) if status.success() => Err(Unanswered::Failed(error)),
        _ => Ok(Output {
            status,
            stdout,
            stderr,
        }),
    }
}

fn forward(mut pipe: impl Read, index: usize, sender: &mpsc::Sender<Event>) {
    let mut buffer = vec![0; 64 * 1024];
    let result = loop {
        match pipe.read(&mut buffer) {
            Ok(0) => break Ok(()),
            Ok(count) => {
                let bytes = buffer[..count].to_vec();
                if sender.send(Event::Bytes(index, bytes)).is_err() {
                    return;
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(error) => break Err(error),
        }
    };
    let _ = sender.send(Event::End(result));
}

const FIRST_PAUSE: Duration = Duration::from_micros(20);
const LONGEST_PAUSE: Duration = Duration::from_millis(25);

/// An eighth of the wait so far: doubling it instead made a scan of a thousand
/// repositories a few percent slower.
fn next_pause(waited: Duration) -> Duration {
    (waited / 8).clamp(FIRST_PAUSE, LONGEST_PAUSE)
}

/// A killed process normally ends at once. One held by the kernel (a dead
/// network folder) may not, and is then waited for on a thread of its own.
const ENDING: Duration = Duration::from_secs(1);

/// Ends a child that was not waited for, with everything below it, and waits
/// for it. A process below it whose own parent has already ended is not found;
/// when the processes cannot be listed, only the child itself is ended.
fn end(mut child: Child) {
    #[cfg(all(test, unix))]
    tests::ENDED.with(|ended| ended.set(ended.get() + 1));
    #[cfg(unix)]
    end_tree(child.id());
    let _ = child.kill();
    let mut waited = Duration::ZERO;
    let mut pause = FIRST_PAUSE;
    while waited < ENDING {
        match child.try_wait() {
            Ok(None) => {}
            _ => return,
        }
        std::thread::sleep(pause);
        waited += pause;
        pause = next_pause(waited);
    }
    let _ = std::thread::Builder::new().spawn(move || child.wait());
}

/// Git may be a script that runs the real one, or may have started a helper.
/// Each parent is suspended before its children are looked up: it cannot wait
/// for them any more, so their process IDs stay theirs until they are killed,
/// the deepest first. No process group of its own: Ctrl-C in a terminal must
/// go on reaching Git.
#[cfg(unix)]
fn end_tree(root: u32) {
    const DEEPEST: usize = 16;
    const SIGKILL: i32 = 9;
    unsafe extern "C" {
        fn kill(pid: i32, signal: i32) -> i32;
    }
    let mut found = vec![root];
    let mut level = found.clone();
    for _ in 0..DEEPEST {
        let suspended = Command::new("/bin/kill")
            .args(["-STOP", "--"])
            .args(level.iter().map(u32::to_string))
            .env_clear()
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        // Below a parent that still runs no process ID is certain.
        if suspended.is_err() {
            break;
        }
        level = crate::agent_runner::children_of(&level);
        if level.is_empty() {
            break;
        }
        found.extend(&level);
    }
    // Not through another program: if that could not start, the suspended
    // processes would stay so.
    for pid in found.into_iter().rev() {
        if let Ok(pid) = i32::try_from(pid) {
            // SAFETY: kill takes two integers and touches no memory. `pid` is
            // above 1: a child of Kinana, or listed by `children_of`.
            unsafe { kill(pid, SIGKILL) };
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::cell::Cell;

    thread_local! {
        /// The children this thread ended by signals.
        pub(super) static ENDED: Cell<usize> = const { Cell::new(0) };
    }

    /// Git ends without reading a list longer than a pipe holds.
    #[test]
    fn a_broken_input_pipe_is_a_failure_and_signals_nothing() {
        let run = |script: &str| {
            let input = "x".repeat(4 * 1024 * 1024);
            let mut command = Command::new("/bin/sh");
            command.args(["-c", script]).stderr(Stdio::piped());
            Running::default().output(&mut command, Some(input), Duration::from_secs(20))
        };
        for _ in 0..5 {
            let Err(Unanswered::Failed(error)) = run("exit 0") else {
                panic!("a list that was not read passed for a whole answer");
            };
            assert_eq!(error.kind(), std::io::ErrorKind::BrokenPipe);
            // Its own failure says more than the pipe.
            let output = run("echo why >&2; exit 3").unwrap();
            assert_eq!(output.status.code(), Some(3));
            assert_eq!(output.stderr, b"why\n");
        }
        assert_eq!(ENDED.with(Cell::get), 0);
    }
}
