//! Asks Claude about the next skills of a batch while the batch waits for the
//! one in turn. Only the waiting overlaps: every answer is used in the order
//! of the batch, by the thread that runs it, as when one skill was asked at a
//! time.
use super::{ClassifyControl, Target, cancelled};
use crate::{
    BoxConfig, ClaudeEventSummary, ClaudeSettings, Result, SkillRecord,
    agent_runner::{self, AgentOutcome, AllowedValues},
    vault::Vault,
};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, PoisonError, mpsc},
    thread::JoinHandle,
    time::{Duration, Instant},
};

/// Skills asked at the same time: the one in turn and those right after it.
/// Never one further ahead, so a stop wastes at most the calls of the three
/// skills after it and, for a limit, the one call that was repeated: seven,
/// and never more than the retry ceiling the user confirmed. Each agent is a
/// process of about 250 MB, and starting more at once comes closer to the
/// provider's rate limits, which are not published.
pub const CLAUDE_SKILLS_AT_ONCE: usize = 4;

fn at_once() -> usize {
    #[cfg(all(test, unix))]
    if let Some(at_once) = tests::AT_ONCE.get() {
        return at_once;
    }
    CLAUDE_SKILLS_AT_ONCE
}

/// What every request of the run shares.
pub(super) struct Shared {
    pub vault: Vault,
    pub existing: Arc<Vec<SkillRecord>>,
    pub config: BoxConfig,
    pub guide: Option<String>,
    pub claude: ClaudeSettings,
    pub claude_events: bool,
}

pub(super) struct Answer {
    pub outcome: Result<AgentOutcome>,
    /// How much of the skill's time limit the call used.
    pub spent: Duration,
    /// Another call ran during this one.
    overlapped: bool,
}

impl Answer {
    /// A usage limit that running several calls at once may have caused, for
    /// a skill with a call left. It proves nothing about the skill asked
    /// alone.
    pub fn limited_together(&self) -> bool {
        self.overlapped
            && matches!(&self.outcome, Ok(AgentOutcome { stop: Some(stop), attempts, .. })
                if stop.code == "AGENT_USAGE_LIMIT" && *attempts < agent_runner::CALLS_PER_SKILL)
    }
}

/// Tells a call whether it ran alone.
#[derive(Default)]
struct Running {
    now: usize,
    begun: usize,
}

struct Call {
    started: Instant,
    answer: mpsc::Receiver<Answer>,
    thread: JoinHandle<()>,
}

impl Call {
    /// The answer, or `None` while the call still runs after `wait`.
    fn wait(&self, wait: Duration) -> Option<Answer> {
        match self.answer.recv_timeout(wait) {
            Ok(answer) => Some(answer),
            Err(mpsc::RecvTimeoutError::Timeout) => None,
            Err(mpsc::RecvTimeoutError::Disconnected) => panic!("a classification call panicked"),
        }
    }
}

/// Calls whose answers the run never used.
#[derive(Default)]
pub(super) struct Unused {
    pub attempts: usize,
    pub claude_events: Vec<ClaudeEventSummary>,
}

pub(super) struct Ahead {
    shared: Arc<Shared>,
    /// Stops the calls started here. The run's own control may be absent
    /// (CLI), and a stop the run decides is not the user's cancellation.
    control: Arc<ClassifyControl>,
    running: Arc<Mutex<Running>>,
    /// Started and not used yet, in batch order; the first is in turn.
    calls: VecDeque<Call>,
}

const POLL: Duration = Duration::from_millis(5);

impl Ahead {
    pub fn new(shared: Shared) -> Self {
        Self {
            shared: Arc::new(shared),
            control: Arc::default(),
            running: Arc::default(),
            calls: VecDeque::new(),
        }
    }

    /// Starts the skill in turn and those after it, up to the bound. Nothing
    /// once a call failed, or for the only skill left: the run then asks by
    /// itself, one at a time.
    pub fn start(&mut self, target: &Target, waiting: &VecDeque<Target>) {
        if self.calls.is_empty() && waiting.is_empty() || at_once() < 2 {
            return;
        }
        let next = std::iter::once(target).chain(waiting);
        for target in next.take(at_once()).skip(self.calls.len()) {
            if self.control.has_failed_call() {
                return;
            }
            let (id, raw, files) = (target.id.clone(), target.raw.clone(), target.files.clone());
            let (shared, control) = (self.shared.clone(), self.control.clone());
            let running = self.running.clone();
            let (send, answer) = mpsc::channel();
            let started = Instant::now();
            let call = move || {
                let running = || running.lock().unwrap_or_else(PoisonError::into_inner);
                let (others, begun) = {
                    let mut running = running();
                    running.now += 1;
                    running.begun += 1;
                    (running.now > 1, running.begun)
                };
                let request = agent_runner::ClassificationRequest {
                    id: &id,
                    raw: &raw,
                    files: &files,
                    allowed: AllowedValues::from(&shared.config),
                    existing: &shared.existing,
                    requested: "claude",
                    guide: shared.guide.as_deref(),
                    pi: None,
                    pi_plan: None,
                    pi_unreviewed: None,
                    claude: Some(&shared.claude),
                    claude_events: shared.claude_events,
                    deadline: Some(started + agent_runner::skill_timeout()),
                    attempts_used: 0,
                };
                let outcome =
                    agent_runner::classify_controlled(&shared.vault, request, Some(&control));
                if !matches!(&outcome, Ok(outcome) if outcome.proposal.is_some()) {
                    control.note_failed_call();
                }
                let overlapped = {
                    let mut running = running();
                    running.now -= 1;
                    others || running.begun != begun
                };
                let _sent = send.send(Answer {
                    outcome,
                    spent: started.elapsed(),
                    overlapped,
                });
            };
            // Without a thread this skill, and so those after it, wait for
            // their turn.
            let Ok(thread) = std::thread::Builder::new()
                .name("kinana-classify".into())
                .spawn(call)
            else {
                return;
            };
            self.calls.push_back(Call {
                started,
                answer,
                thread,
            });
        }
    }

    /// How long the skill now in turn has been running already.
    pub fn head_start(&self) -> Duration {
        self.calls
            .front()
            .map_or(Duration::ZERO, |call| call.started.elapsed())
    }

    /// Waits for the answer of the skill in turn. `None` when it was not
    /// started here.
    pub fn take(&mut self, control: Option<&ClassifyControl>) -> Option<Answer> {
        let first = self.calls.front()?;
        let answer = loop {
            if let Some(answer) = first.wait(POLL) {
                break answer;
            }
            if control.is_some_and(ClassifyControl::is_cancelled) {
                // Left with the others, for `stop` to end and count.
                return Some(Answer {
                    outcome: Err(cancelled()),
                    spent: Duration::ZERO,
                    overlapped: false,
                });
            }
        };
        if let Some(call) = self.calls.pop_front() {
            let _joined = call.thread.join();
        }
        Some(answer)
    }

    /// Nothing more is asked ahead: a call failed.
    pub fn fail(&self) {
        self.control.note_failed_call();
    }

    /// Waits until no call runs, so that the next one runs alone. The
    /// answers stay for their turn. Returns the time it took; a cancellation
    /// ends the wait.
    pub fn settle(&self, control: Option<&ClassifyControl>) -> Duration {
        let began = Instant::now();
        while self.calls.iter().any(|call| !call.thread.is_finished())
            && !control.is_some_and(ClassifyControl::is_cancelled)
        {
            std::thread::sleep(POLL);
        }
        began.elapsed()
    }

    /// Stops every call at once with all its processes, and returns what they
    /// spent. A stop saves nothing for the skills after it, so an answer that
    /// already arrived is not used either.
    pub fn stop(&mut self) -> Unused {
        self.control.note_failed_call();
        self.control.cancel();
        let mut unused = Unused::default();
        for call in self.calls.drain(..) {
            if let Ok(Answer {
                outcome: Ok(mut outcome),
                ..
            }) = call.answer.recv()
            {
                unused.attempts += outcome.attempts;
                unused.claude_events.append(&mut outcome.claude_events);
            }
            let _joined = call.thread.join();
        }
        unused
    }
}

/// An error leaves no agent running either.
impl Drop for Ahead {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(all(test, unix))]
mod tests;
