//! Only a fake `claude` on a private PATH is ever started, by a child process
//! with its own environment.
use super::super::*;
use super::CLAUDE_SKILLS_AT_ONCE;
use std::{
    cell::Cell,
    path::PathBuf,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

thread_local! {
    pub(super) static AT_ONCE: Cell<Option<usize>> = const { Cell::new(None) };
}

const ROOT: &str = "KINANA_AHEAD_TEST_ROOT";
const SKILLS: usize = 8;

/// `plan/<skill>` sets `delay` and `mode`, and may set `wait`, the number of
/// calls that must run first, and `seq`, the modes of its first calls; `calls` gets a line per model call
/// and `requests` what each one was given, without the random delimiter.
const FAKE: &str = r#"#!/bin/sh
root='@ROOT@'
case "$1" in
--help) exec /bin/cat "$root/help" ;;
--version) echo '2.1.319 (Claude Code)'; exit ;;
esac
text=$(/bin/cat)
id=$(printf '%s\n' "$text" | /usr/bin/sed -n 's/^name: //p' | /usr/bin/head -1)
echo "$id" >> "$root/calls"
printf '%s\n%s\n' "$*" "$text" | /usr/bin/sed -E 's/skill-[0-9a-f]{32}/skill-X/g' > "$root/requests/$id"
. "$root/plan/$id"
while [ "$(/usr/bin/wc -l < "$root/calls")" -lt "${wait:-0}" ]; do /bin/sleep 0.02; done
if [ -n "${seq:-}" ]; then
  mode=$(echo $seq ok | /usr/bin/cut -d ' ' -f "$(/usr/bin/grep -c "^$id\$" "$root/calls")")
fi
say() { printf '%s\n' "$1"; }
init='{"type":"system","subtype":"init","tools":["StructuredOutput"]}'
bad() { say '{"type":"result","subtype":"success","is_error":false,"structured_output":{"category":"nowhere"}}'; }
stop() { say "{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":true,\"result\":\"$1\"}"; exit 1; }
if [ "$mode" = tree ]; then
  # A helper in a session of its own, which only its own agent waits for.
  /usr/bin/perl -MPOSIX -e 'POSIX::setsid(); open F, ">>", $ARGV[0]; print F "$$\n"; close F; close STDIN; close STDOUT; close STDERR; sleep $ARGV[2]; open F, ">", $ARGV[1]; sleep 60' "$root/pids" "$root/helped-$id" "$delay" &
  echo $$ >> "$root/pids"
  say "$init"
  while [ ! -e "$root/helped-$id" ]; do /bin/sleep 0.02; done
  delay=0
else
  say "$init"
fi
/bin/sleep "$delay"
case "$mode" in
fail) exit 1 ;;
limit) stop "You've hit your limit" ;;
together)
  # Limited at first; then answers only a call that runs alone.
  if [ ! -e "$root/once-$id" ]; then
    : > "$root/once-$id"
    /bin/sleep 0.2
    stop 'API Error: 429 Too many requests'
  fi
  : > "$root/live-$id"
  /bin/sleep 0.2
  if [ "$(/bin/ls "$root" | /usr/bin/grep -c '^live-')" != 1 ]; then stop 'API Error: 429 Too many requests'; fi
  /bin/rm "$root/live-$id" ;;
beside)
  : > "$root/live-$id"
  /bin/sleep 2
  /bin/rm "$root/live-$id" ;;
hang-again)
  if [ -e "$root/once-$id" ]; then /bin/sleep 60; fi
  : > "$root/once-$id"
  stop 'API Error: 429 Too many requests' ;;
login) stop 'Not logged in · Please run /login' ;;
invalid) bad; exit ;;
once) if [ ! -e "$root/once-$id" ]; then : > "$root/once-$id"; bad; exit; fi ;;
flood) /usr/bin/head -c 300000 /dev/zero | /usr/bin/tr '\0' x; exit ;;
esac
say '{"type":"result","subtype":"success","is_error":false,"structured_output":{"category":"security","category_reason":"Fits '"$id"'.","stack":[],"stage":["review"],"tags":["'"$id"'"],"role":"Role of '"$id"'","when_to_use":"Now","when_not":"Never","improved_description":"Better '"$id"'.","overlaps_with":["1"],"confidence":0.9,"description_support":[]}}'
"#;

/// Runs `test` of this file again with the fake as the only agent.
fn in_child(test: &str, extra: &[(&str, &str)]) {
    use std::os::unix::fs::PermissionsExt;
    let root = std::env::temp_dir()
        .canonicalize()
        .unwrap()
        .join(format!("kinana-ahead-{}-{test}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    for directory in ["bin", "home", "plan", "requests"] {
        fs::create_dir_all(root.join(directory)).unwrap();
    }
    fs::write(
        root.join("help"),
        include_str!("../../../../../tests/fixtures/classification/claude-help.txt"),
    )
    .unwrap();
    let fake = root.join("bin/claude");
    fs::write(&fake, FAKE.replace("@ROOT@", root.to_str().unwrap())).unwrap();
    fs::set_permissions(&fake, fs::Permissions::from_mode(0o700)).unwrap();
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "--nocapture"])
        .arg(format!("classify::ahead::tests::{test}"))
        .env(
            "PATH",
            std::env::join_paths([&root.join("bin"), Path::new("/usr/bin"), Path::new("/bin")])
                .unwrap(),
        )
        .env("HOME", root.join("home"))
        .env(ROOT, &root)
        .envs(extra.iter().copied())
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && text.contains("1 passed"),
        "{text}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    fs::remove_dir_all(&root).unwrap();
}

fn root() -> Option<PathBuf> {
    std::env::var_os(ROOT).map(PathBuf::from)
}

fn id(n: usize) -> String {
    format!("s{n:02}")
}

fn vault(root: &Path, skills: usize) -> Vault {
    let vault = Vault::new(root.join("vault"), root.join("state/index.db"));
    vault.init(false).unwrap();
    for n in 0..skills {
        let source = root.join("sources").join(id(n));
        fs::create_dir_all(&source).unwrap();
        fs::write(
            source.join("SKILL.md"),
            format!(
                "---\nname: {0}\ndescription: Review {0}\n---\n# {0}\n",
                id(n)
            ),
        )
        .unwrap();
        crate::import::add(
            &vault,
            source.to_str().unwrap(),
            &root.join("scratch").join(id(n)),
            &crate::ImportOptions::default(),
        )
        .unwrap();
    }
    vault
}

fn plan(root: &Path, n: usize, mode: &str, delay: f64) {
    let _ = fs::remove_file(root.join(format!("once-{}", id(n))));
    fs::write(
        root.join("plan").join(id(n)),
        format!("mode={mode}\ndelay={delay:.2}\n"),
    )
    .unwrap();
}

fn all(agent: &str) -> ClassifyOptions {
    ClassifyOptions {
        all: true,
        agent: agent.into(),
        confirmed: true,
        claude_events: true,
        ..Default::default()
    }
}

fn lines(path: &Path) -> Vec<String> {
    fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect()
}

fn git(vault: &Vault, args: &[&str]) -> String {
    let output = Command::new("/usr/bin/git")
        .arg("-C")
        .arg(&vault.root)
        .args(args)
        .output()
        .unwrap();
    assert!(output.status.success(), "{args:?}");
    String::from_utf8(output.stdout).unwrap()
}

/// What one run left: the report without its times, and the commit. The
/// vault is then put back.
struct Ran {
    report: serde_json::Value,
    commit: String,
    calls: Vec<String>,
    requests: BTreeMap<String, String>,
}

fn run(root: &Path, vault: &Vault, agent: &str, at_once: usize) -> Ran {
    let _ = fs::remove_file(root.join("calls"));
    for n in 0..SKILLS {
        let _ = fs::remove_file(root.join("requests").join(id(n)));
        let _ = fs::remove_file(root.join(format!("once-{}", id(n))));
    }
    let skills = fs::read_dir(vault.root.join("skills")).unwrap().count();
    let head = git(vault, &["rev-parse", "HEAD"]);
    AT_ONCE.set(Some(at_once));
    let control = ClassifyControl::default();
    let report = classify_with_control(vault, &all(agent), &control).unwrap();
    AT_ONCE.set(None);
    let progress = control.progress();
    assert_eq!(progress.total, skills);
    // The retry ceiling the user confirms.
    assert!(report.agent_calls <= 2 * skills, "{}", report.agent_calls);
    assert_eq!(progress.completed, report.items.len());
    assert_eq!(progress.skipped, report.skipped.len());
    let mut report = serde_json::to_value(report).unwrap();
    for skipped in report["skipped"].as_array_mut().into_iter().flatten() {
        skipped.as_object_mut().unwrap().remove("skipped_at");
    }
    let commit = git(
        vault,
        &["log", "--format=%T %s", &format!("{}..HEAD", head.trim())],
    );
    git(vault, &["reset", "-q", "--hard", head.trim()]);
    assert_eq!(git(vault, &["status", "--porcelain"]), "");
    let temporary = root.join("state/tmp");
    assert_eq!(fs::read_dir(temporary).unwrap().count(), 0);
    Ran {
        report,
        commit,
        calls: lines(&root.join("calls")),
        requests: fs::read_dir(root.join("requests"))
            .unwrap()
            .map(|entry| {
                let entry = entry.unwrap();
                (
                    entry.file_name().to_string_lossy().into_owned(),
                    fs::read_to_string(entry.path()).unwrap(),
                )
            })
            .collect(),
    }
}

/// Cancels a run whose agents would go on for about a minute.
fn cancel(
    control: &ClassifyControl,
    run: std::thread::ScopedJoinHandle<'_, Result<ClassifyReport>>,
) -> ClassifyReport {
    let cancelled = Instant::now();
    assert!(control.cancel());
    let report = run.join().unwrap().unwrap();
    assert!(cancelled.elapsed() < Duration::from_secs(25));
    report
}

/// The same answers, in whatever order they arrive, leave the same report,
/// commit and tree as one skill at a time. Only the calls spent on skills
/// after a stop differ: they are counted, and there is a most.
#[test]
fn any_order_of_answers_gives_the_result_of_one_at_a_time_for_claude() {
    match root() {
        Some(root) => compare_with_one_at_a_time(&root, "claude"),
        None => in_child(
            "any_order_of_answers_gives_the_result_of_one_at_a_time_for_claude",
            &[],
        ),
    }
}

#[test]
fn any_order_of_answers_gives_the_result_of_one_at_a_time_for_auto() {
    match root() {
        Some(root) => compare_with_one_at_a_time(&root, "auto"),
        None => in_child(
            "any_order_of_answers_gives_the_result_of_one_at_a_time_for_auto",
            &[],
        ),
    }
}

fn compare_with_one_at_a_time(root: &Path, agent: &str) {
    let vault = vault(root, SKILLS);
    // xorshift: the same plans on every run.
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    let mut random = |below: u64| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state % below
    };
    let faults = ["", "", "invalid", "once", "flood", "fail", "limit", "login"];
    let mut stops = 0;
    for (round, fault) in faults.into_iter().enumerate() {
        let other = faults[random(8) as usize];
        let (at, then) = (random(SKILLS as u64), random(SKILLS as u64));
        for n in 0..SKILLS {
            let mode = match n as u64 {
                n if n == at && !fault.is_empty() => fault,
                n if n == then && round % 3 == 0 && !other.is_empty() => other,
                _ => "ok",
            };
            plan(root, n, mode, 0.0);
        }
        let one = run(root, &vault, agent, 1);
        for n in 0..SKILLS {
            let path = root.join("plan").join(id(n));
            let text = fs::read_to_string(&path).unwrap();
            let delay = format!("delay=0.{:02}", random(30));
            fs::write(path, text.replace("delay=0.00", &delay)).unwrap();
        }
        let at_once = [2, CLAUDE_SKILLS_AT_ONCE, 8][round % 3];
        let mut many = run(root, &vault, agent, at_once);

        let context = format!("round {round}: {fault} at {at}, {other} at {then}");
        assert_eq!(many.commit, one.commit, "{context}");
        for (id, request) in &one.requests {
            assert_eq!(&many.requests[id], request, "{context}");
        }
        let (calls, expected) = (
            many.report["agent_calls"].clone(),
            &one.report["agent_calls"],
        );
        let extra = calls.as_u64().unwrap() - expected.as_u64().unwrap();
        // A call stopped before the fake wrote its line still counts.
        assert!(
            many.calls.len() as u64 <= calls.as_u64().unwrap(),
            "{context}"
        );
        if one.report.get("stopped").is_some() {
            stops += 1;
            assert!(extra < 2 * at_once as u64, "{context}: {extra}");
            let events = one.report["claude_events"].as_array().unwrap().len();
            many.report["claude_events"]
                .as_array_mut()
                .unwrap()
                .truncate(events);
            many.report["agent_calls"] = expected.clone();
        } else {
            assert_eq!(many.calls.len(), one.calls.len(), "{context}");
        }
        assert_eq!(many.report, one.report, "{context}");
    }
    assert!(stops >= 3, "{stops}");
}

/// After a failed call every further skill is asked alone, in order.
#[test]
fn a_failed_call_ends_the_asking_ahead() {
    let Some(root) = root() else {
        return in_child("a_failed_call_ends_the_asking_ahead", &[]);
    };
    let vault = vault(&root, SKILLS);
    for n in 0..SKILLS {
        plan(&root, n, "ok", 0.3);
    }
    // Its first answer is refused at once, long before the others arrive.
    plan(&root, 1, "once", 0.0);
    let ran = run(&root, &vault, "claude", 4);
    assert_eq!(ran.report["agent_calls"], SKILLS + 1);
    let mut first = ran.calls[..5].to_vec();
    first.sort();
    assert_eq!(first, [id(0), id(1), id(1), id(2), id(3)]);
    assert_eq!(ran.calls[5..], (4..SKILLS).map(id).collect::<Vec<_>>());
}

/// Each agent detaches a helper and answers only after its helper has worked.
/// Agents that end first must leave the helpers of the others alone; a cancel
/// ends every agent and helper, and the completed skills are saved.
#[test]
fn agents_keep_their_own_helpers_and_a_cancel_ends_them_all() {
    let Some(root) = root() else {
        return in_child(
            "agents_keep_their_own_helpers_and_a_cancel_ends_them_all",
            &[],
        );
    };
    let vault = vault(&root, SKILLS);
    // A helper left behind within one look at the process table (20 ms) may
    // escape, a known limit, so even the first agent runs for a second.
    for n in 0..SKILLS {
        plan(&root, n, "tree", if n < 4 { n as f64 + 1.0 } else { 50.0 });
    }
    let control = ClassifyControl::default();
    let report = std::thread::scope(|scope| {
        let run = scope.spawn(|| classify_with_control(&vault, &all("claude"), &control));
        // Four answered and four more agents run, each with its helper.
        let limit = Instant::now() + Duration::from_secs(60);
        while control.progress().completed < 4 || lines(&root.join("pids")).len() < 16 {
            assert!(Instant::now() < limit, "{:?}", lines(&root.join("pids")));
            assert!(!run.is_finished());
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(control.progress().current_id, Some(id(4)));
        cancel(&control, run)
    });
    assert_eq!(report.stopped.unwrap().reason_code, "CANCELLED");
    assert_eq!(report.items.len(), 4);
    assert!(report.committed);
    assert_eq!(report.agent_calls, 8);
    for pid in lines(&root.join("pids")) {
        let state = Command::new("/bin/ps")
            .args(["-o", "stat=", "-p", &pid])
            .output()
            .unwrap();
        let state = String::from_utf8_lossy(&state.stdout);
        assert!(
            state.trim().is_empty() || state.starts_with('Z'),
            "{pid}: {state}"
        );
    }
}

/// The time limit belongs to a skill and counts from its own start: one that
/// never answers is skipped alone, and an answer that waited for its turn
/// longer than the limit is still used.
#[test]
fn a_skill_that_times_out_is_skipped_and_the_others_are_kept() {
    let Some(root) = root() else {
        return in_child(
            "a_skill_that_times_out_is_skipped_and_the_others_are_kept",
            &[("KINANA_TEST_SKILL_TIMEOUT_MS", "8000")],
        );
    };
    let vault = vault(&root, SKILLS);
    for n in 0..SKILLS {
        plan(&root, n, "ok", 0.0);
    }
    plan(&root, 0, "ok", 60.0);
    let ran = run(&root, &vault, "claude", 4);
    assert_eq!(ran.report["skipped"][0]["id"], id(0));
    assert_eq!(ran.report["skipped"][0]["reason_code"], "AGENT_TIMEOUT");
    assert_eq!(ran.report["items"].as_array().unwrap().len(), SKILLS - 1);
    assert_eq!(ran.report["agent_calls"], SKILLS);
    assert!(ran.report.get("stopped").is_none());
}

/// A provider that refuses calls because several run at once loses nothing:
/// each skill it limited is asked once more, alone.
#[test]
fn a_limit_caused_by_asking_together_loses_no_skill() {
    let Some(root) = root() else {
        return in_child("a_limit_caused_by_asking_together_loses_no_skill", &[]);
    };
    let vault = vault(&root, SKILLS);
    for n in 0..SKILLS {
        plan(&root, n, "ok", 0.0);
    }
    let one = run(&root, &vault, "claude", 1);
    for n in 0..SKILLS {
        plan(&root, n, "together\nwait=4", 0.0);
    }
    // Of the four asked together three meet the limit at once; the other one
    // still runs for a while, and its answer is used at its turn.
    plan(&root, 3, "beside", 0.0);
    for n in 4..SKILLS {
        plan(&root, n, "ok", 0.0);
    }
    let mut many = run(&root, &vault, "claude", 4);
    assert_eq!(many.report["agent_calls"], SKILLS + 3);
    assert_eq!(many.calls.len(), SKILLS + 3);
    let alone: Vec<_> = (0..SKILLS).filter(|n| *n != 3).map(id).collect();
    assert_eq!(many.calls[4..], alone);
    assert_eq!(many.commit, one.commit);
    for n in 0..3 {
        // The limited call counts as the skill's own.
        assert_eq!(many.report["items"][n]["attempts"], 2);
        many.report["items"][n]["attempts"] = 1.into();
    }
    for key in ["agent_calls", "claude_events"] {
        many.report[key] = one.report[key].clone();
    }
    assert_eq!(many.report, one.report);
}

/// A real limit costs one call more than the four asked together, and stops
/// with the report of one at a time. Sign-in is never asked again.
#[test]
fn a_real_limit_is_asked_once_more_and_stops_the_run() {
    let Some(root) = root() else {
        return in_child("a_real_limit_is_asked_once_more_and_stops_the_run", &[]);
    };
    let vault = vault(&root, SKILLS);
    for (mode, calls) in [("limit", 5), ("login", 4)] {
        for n in 0..SKILLS {
            plan(&root, n, "ok", 0.0);
        }
        plan(&root, 0, mode, 0.0);
        let one = run(&root, &vault, "claude", 1);
        assert_eq!(one.report["agent_calls"], 1);
        plan(&root, 0, &format!("{mode}\nwait=4"), 0.0);
        let many = run(&root, &vault, "claude", 4);
        assert_eq!(many.report["agent_calls"], calls, "{mode}");
        assert_eq!(many.report["stopped"], one.report["stopped"], "{mode}");
        assert_eq!(many.report["items"], one.report["items"], "{mode}");
        assert_eq!(many.commit, one.commit, "{mode}");
    }
}

/// The lone call is the skill's second and last: a malformed answer then
/// skips the skill, and a skill limited on its second call has none left.
#[test]
fn asking_again_stays_within_two_calls_for_a_skill() {
    let Some(root) = root() else {
        return in_child("asking_again_stays_within_two_calls_for_a_skill", &[]);
    };
    let vault = vault(&root, 2);
    for n in 0..2 {
        plan(&root, n, "ok\nwait=2\nseq='limit invalid'", 0.0);
    }
    let ran = run(&root, &vault, "claude", 4);
    assert_eq!(ran.report["agent_calls"], 4);
    assert!(ran.report.get("stopped").is_none());
    for n in 0..2 {
        let skipped = &ran.report["skipped"][n];
        assert_eq!(skipped["reason_code"], "INVALID_AGENT_PROPOSAL");
        assert_eq!(skipped["attempts"], 2);
    }
    for n in 0..2 {
        plan(&root, n, "ok\nwait=2\nseq='invalid limit invalid'", 0.0);
    }
    let ran = run(&root, &vault, "claude", 4);
    assert_eq!(ran.report["stopped"]["reason_code"], "AGENT_USAGE_LIMIT");
    assert_eq!(ran.report["items"].as_array().unwrap().len(), 0);
}

/// The clock of a skill shows the time it used, not its wait for others, and
/// a cancel ends the call that asks it again.
#[test]
fn a_cancel_ends_the_second_call_and_the_clock_is_the_skill_s_own() {
    let Some(root) = root() else {
        return in_child(
            "a_cancel_ends_the_second_call_and_the_clock_is_the_skill_s_own",
            &[],
        );
    };
    let vault = vault(&root, SKILLS);
    for n in 0..SKILLS {
        plan(&root, n, "ok", 0.0);
    }
    plan(&root, 0, "ok", 2.0);
    plan(&root, 1, "ok", 5.0);
    plan(&root, 2, "hang-again", 0.5);
    let control = ClassifyControl::default();
    let report = std::thread::scope(|scope| {
        let run = scope.spawn(|| classify_with_control(&vault, &all("claude"), &control));
        let limit = Instant::now() + Duration::from_secs(60);
        let wait = |ready: &dyn Fn(&ClassifyProgress) -> bool| {
            loop {
                let progress = control.progress();
                if ready(&progress) {
                    return progress.current_head_start_ms;
                }
                assert!(Instant::now() < limit && !run.is_finished());
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        // Asked with the first one, so it has run for two seconds by now.
        let used = wait(&|now| now.current_id == Some(id(1)));
        assert!(used >= 1500, "{used}");
        // Waited five seconds for its turn, then started over.
        let again = || {
            lines(&root.join("calls"))
                .iter()
                .filter(|c| **c == id(2))
                .count()
                == 2
        };
        let used = wait(&|now| now.current_id == Some(id(2)) && again());
        assert!(used < 1500, "{used}");
        cancel(&control, run)
    });
    assert_eq!(report.stopped.unwrap().reason_code, "CANCELLED");
    assert_eq!(report.items.len(), 2);
    assert!(report.committed);
    assert_eq!(report.agent_calls, 5);
}
