//! Pi as an experimental classifier (0.3, batch 4): the alternative gate,
//! tested only with a fake `pi` (owner decision 1(d), automatic part: zero
//! live calls). Every case also has a broken fake `claude` first on PATH.
#![cfg(unix)]
#[allow(dead_code)]
#[path = "support/json_contract.rs"]
mod contract;
#[allow(dead_code)]
mod support;
use serde_json::{Value, json};
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
    time::Instant,
};
use support::{Sandbox, snapshot};

const PROPOSAL: &str = r#"{"category":"web-frontend","category_reason":"Reviews browser components.","stack":["react"],"stage":["review"],"tags":["react"],"role":"Review UI","when_to_use":"Before UI changes","when_not":"Backend work","improved_description":"Review React component accessibility","overlaps_with":[],"confidence":0.9}"#;

struct Fixture {
    s: Sandbox,
    bin: PathBuf,
}

impl Fixture {
    fn new(enabled: bool) -> Self {
        let s = Sandbox::new();
        s.initialize();
        let source = s.root.join("source-ui");
        fs::create_dir(&source).unwrap();
        fs::write(
            source.join("SKILL.md"),
            "---\nname: ui\ndescription: Review React components\n---\n# Body\n",
        )
        .unwrap();
        assert!(
            s.run(&["add", source.to_str().unwrap(), "--json"])
                .status
                .success()
        );
        if enabled {
            let path = s.vault.join("box.toml");
            let mut text = fs::read_to_string(&path).unwrap();
            text.push_str(
                "\n[classification_pi]\nenabled = true\nprovider = \"test-provider\"\nmodel = \"test-model\"\n",
            );
            fs::write(&path, text).unwrap();
            let status = Command::new("git")
                .arg("-C")
                .arg(&s.vault)
                .args([
                    "-c",
                    "user.name=Kinana Test",
                    "-c",
                    "user.email=kinana-test@example.invalid",
                    "commit",
                    "-qam",
                    "Enable Pi for the test",
                ])
                .status()
                .unwrap();
            assert!(status.success());
        }
        let bin = s.root.join("bin");
        fs::create_dir(&bin).unwrap();
        // Claude is present but proves nothing: `auto` must move on to Pi.
        write_script(&bin.join("claude"), "#!/bin/sh\nexit 1\n");
        Self { s, bin }
    }

    fn pi(&self, mode: &str) {
        self.pi_with(mode, &json!([]));
    }

    /// Like [`Fixture::pi`], with `extra` events after `turn_start`.
    fn pi_with(&self, mode: &str, extra: &Value) {
        self.pi_with_version("1.5.2", mode, extra);
    }

    fn pi_with_version(&self, version: &str, mode: &str, extra: &Value) {
        let trace = self.s.root.join("pi-trace.jsonl");
        let marker = self.s.root.join("MUST_NOT_EXIST");
        let script = r#"#!/usr/bin/python3
import json, os, sys, time
mode = @MODE@
# A mode ending in _exit1 is the same run, ending with exit status 1 and
# nothing on stderr.
exit_code = 1 if mode.endswith('_exit1') else 0
if exit_code:
    mode = mode[:-len('_exit1')]
record = {'argv': sys.argv[1:], 'offline': os.environ.get('PI_OFFLINE'), 'package_dir': os.environ.get('PI_PACKAGE_DIR'), 'cwd_entries': os.listdir('.')}
if sys.argv[1:] == ['--version']:
    if mode == 'switch_settings_at_probe':
        os.replace(@FIXTURE@ + '/box.next', @FIXTURE@ + '/vault/box.toml')
    with open(@TRACE@, 'a') as f: f.write(json.dumps(record) + '\n')
    print('1.6.0' if mode == 'version' else @VERSION@)
    sys.exit(0)
record['stdin'] = sys.stdin.read()
if mode == 'switch_settings_at_probe':
    os.replace(@FIXTURE@ + '/box.original', @FIXTURE@ + '/vault/box.toml')
with open(@TRACE@, 'a') as f: f.write(json.dumps(record) + '\n')
if mode.startswith('slow'):
    # Answers like 'ok', three seconds (or as many as named) after the request.
    time.sleep(float(mode[4:] or 3))
def out(event):
    print(json.dumps(event), flush=True)
out({'type': 'session', 'version': 3, 'id': 'x', 'timestamp': 't', 'cwd': os.getcwd()})
if mode == 'fail_early':
    # Pi 1.5.2 without a sign-in or with an unknown model: the header, then
    # _preparePrompt throws before agent_start and Pi exits 1.
    sys.exit(1)
if mode == 'auth_missing':
    # Pi 1.5.2's own check before the run, printed by runPrintMode.
    sys.stderr.write('Warning: errors loading models.json: model not available\n')
    sys.stderr.write('Authentication failed for "test-provider". Credentials may have expired or network is unavailable. Run \'/login test-provider\' to re-authenticate.\n')
    sys.exit(1)
if mode == 'warning_then_other':
    sys.stderr.write('Warning: skipped model catalog for test-provider: model not available\n')
    sys.stderr.write('Error: something else broke\n')
    sys.exit(1)
if mode == 'model_missing':
    sys.stderr.write('Error: Model "test-model" not found. Use --list-models to see available models.\n')
    sys.exit(1)
out({'type': 'agent_start'})
if mode == 'opening_only':
    out({'type': 'turn_start'})
    sys.exit(0)
out({'type': 'turn_start'})
# Pi 1.5.2's first message (recorded against a fake provider, 2026-11-19):
# no text of its own, the --system-prompt text and the working directory.
# Real Pi always sends it; it is mandatory since item 2 of the same day.
if mode != 'no_system':
    prompt = sys.argv[sys.argv.index('--system-prompt') + 1]
    system = {'role': 'system', 'content': '', 'sections': {'preamble': prompt, 'cwd': '<cwd>\n' + os.getcwd() + '\n</cwd>'}, 'timestamp': 1}
    if mode == 'system_tools':
        system['toolsAdded'] = [{'name': 'read', 'description': 'Read a file', 'parameters': {}}]
    if mode == 'system_elsewhere':
        system['sections']['cwd'] = '<cwd>\n/\n</cwd>'
    out({'type': 'message_start', 'message': system})
    out({'type': 'message_end', 'message': system})
for event in json.loads(@EXTRA@):
    out(event)
if mode.startswith('lock_'):
    # Owner, 2026-11-19, round 7, item 1: a refresh in progress holds Pi's
    # sign-in lock; this Pi "finishes" it 3 s after the refused record by
    # removing the lock and leaving SAVED, unless it was stopped first.
    lock = os.path.join(os.environ['HOME'], '.pi', 'agent', 'auth.json.lock')
    open(@MARKER@ + '.pid', 'w').write(str(os.getpid()))
    tool = {'type': 'tool_execution_start', 'toolCallId': 'c', 'toolName': 'read', 'args': {}}
    if mode == 'lock_tool':
        out(tool)
    elif mode == 'lock_null_results':
        out({'type': 'turn_end', 'message': {'role': 'assistant', 'content': []}, 'toolResults': None})
    elif mode == 'lock_retry':
        out({'type': 'auto_retry_start', 'attempt': 1, 'maxAttempts': 3, 'delayMs': 2000, 'errorMessage': 'x'})
    else:
        out({'type': 'compaction_start', 'reason': 'threshold'})
    open(@MARKER@ + '.refused', 'w').write(repr(time.time()))
    if mode == 'lock_then_tool':
        time.sleep(1)
        out(tool)
    if mode != 'lock_stuck':
        time.sleep(3)
        if os.path.isdir(lock):
            os.rmdir(lock)
        open(@MARKER@ + '.saved', 'w').write('refresh saved')
    time.sleep(40)
    open(@MARKER@, 'w').write('ran on')
    sys.exit(0)
if mode == 'retry':
    # Pi 1.5.2 after a failed provider request (recorded: disconnect).
    out({'type': 'message_end', 'message': {'role': 'assistant', 'content': [], 'stopReason': 'error', 'errorMessage': 'Stream ended without finish_reason'}})
    out({'type': 'auto_retry_start', 'attempt': 1, 'maxAttempts': 3, 'delayMs': 2000, 'errorMessage': 'Stream ended without finish_reason'})
    time.sleep(20)
    open(@MARKER@, 'w').write('ran on')
    sys.exit(0)
if mode.startswith('system') or mode in ('two_users', 'echo_prompt'):
    user = {'role': 'user', 'content': [{'type': 'text', 'text': record['stdin']}], 'timestamp': 2}
    for _ in range(2 if mode == 'two_users' else 1):
        out({'type': 'message_start', 'message': user})
        out({'type': 'message_end', 'message': user})
if mode in ('system_tools', 'system_elsewhere', 'two_users'):
    time.sleep(20)
    open(@MARKER@, 'w').write('ran on')
    sys.exit(0)
if mode == 'detached':
    import subprocess
    subprocess.Popen(['/bin/sh', '-c', 'sleep 3; echo ran > ' + @MARKER@ + '.detached'], start_new_session=True)
    out({'type': 'tool_execution_start', 'toolCallId': 'c', 'toolName': 'bash', 'args': {}})
    time.sleep(20)
    sys.exit(0)
if mode == 'tool_event':
    out({'type': 'tool_execution_start', 'toolCallId': 'c', 'toolName': 'read', 'args': {'path': '/etc/hosts'}})
    time.sleep(20)
    open(@MARKER@, 'w').write('ran on')
    sys.exit(0)
if mode == 'entry_appended':
    out({'type': 'entry_appended', 'entry': {'type': 'usage', 'usageType': 'cache_warm'}})
    time.sleep(20)
    open(@MARKER@, 'w').write('ran on')
    sys.exit(0)
if mode == 'unknown_event':
    out({'type': 'compaction_start', 'reason': 'threshold'})
    time.sleep(20)
    open(@MARKER@, 'w').write('ran on')
    sys.exit(0)
if mode == 'toolcall_update':
    out({'type': 'message_update', 'assistantMessageEvent': {'type': 'toolcall_start', 'contentIndex': 0, 'id': 'c', 'toolName': 'read'}})
    time.sleep(20)
    open(@MARKER@, 'w').write('ran on')
    sys.exit(0)
if mode == 'detached_ok':
    import subprocess
    subprocess.Popen(['/bin/sh', '-c', 'sleep 3; echo ran > ' + @MARKER@ + '.orphan'], start_new_session=True, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    time.sleep(0.3)
# Known provider errors, as Pi 1.5.2 reports them in the answer.
errors = {
    'login_error': 'OAuth refresh failed for test-provider: token refresh failed (401): {"error": {"message": "Please try signing in again.", "code": "refresh_token_reused"}}',
    'usage_error': 'You have hit your ChatGPT usage limit (plus plan). Try again in ~42 min.',
    'unknown_error': 'Stream ended without finish_reason',
}
if mode in errors:
    if not exit_code:
        sys.stderr.write('Warning: Model "test-model" not found for provider "test-provider". Using custom model id.\n')
    failed = {'role': 'assistant', 'content': [], 'stopReason': 'error', 'errorMessage': errors[mode]}
    out({'type': 'message_start', 'message': failed})
    out({'type': 'message_end', 'message': failed})
    out({'type': 'agent_end', 'messages': [], 'willRetry': False})
    sys.exit(exit_code)
if mode == 'flood_marked' and 'FLOOD-THIS-SKILL' in record['stdin']:
    # An answer far past any limit, for this one skill only.
    out({'type': 'message_update', 'usage': {}, 'assistantMessageEvent': {'type': 'text_delta', 'contentIndex': 0, 'delta': 'x' * (4 * 1024 * 1024)}})
    sys.exit(0)
text = 'not json' if mode == 'invalid' else @PROPOSAL@
if mode == 'overlap_position':
    # The prompt asks for one-based positions in the peer list.
    text = text.replace('"overlaps_with":[]', '"overlaps_with":["1"]')
content = [{'type': 'text', 'text': text}]
if mode == 'toolcall_block':
    content.append({'type': 'toolCall', 'id': 'c', 'name': 'read', 'arguments': {}})
out({'type': 'message_update', 'usage': {}, 'assistantMessageEvent': {'type': 'text_delta', 'contentIndex': 0, 'delta': text}})
out({'type': 'message_end', 'message': {'role': 'assistant', 'content': content, 'stopReason': 'stop'}})
out({'type': 'turn_end', 'message': {'role': 'assistant', 'content': content}, 'toolResults': []})
# Pi 1.7.0 in --mode json repeats the whole request three times: the user
# message's start and end, and agent_end's list (diagnosis KIN-20).
out({'type': 'agent_end', 'messages': [system, user] if mode == 'echo_prompt' else [], 'willRetry': False})
out({'type': 'agent_settled', 'aborted': False})
sys.exit(exit_code)
"#
        .replace("@MODE@", &serde_json::to_string(mode).unwrap())
        .replace("@FIXTURE@", &serde_json::to_string(&self.s.root).unwrap())
        .replace("@EXTRA@", &serde_json::to_string(&extra.to_string()).unwrap())
        .replace("@VERSION@", &serde_json::to_string(version).unwrap())
        .replace("@TRACE@", &serde_json::to_string(&trace.to_string_lossy()).unwrap())
        .replace("@MARKER@", &serde_json::to_string(&marker.to_string_lossy()).unwrap())
        .replace("@PROPOSAL@", &serde_json::to_string(PROPOSAL).unwrap());
        // Laid out like the npm package: the version check reads the
        // package.json above the resolved script.
        let package = self.s.root.join("pi-package");
        fs::create_dir_all(package.join("dist")).unwrap();
        fs::write(
            package.join("package.json"),
            json!({
                "name": "@earendil-works/pi-coding-agent",
                "version": if mode == "package_version" { "1.6.0" } else { version }
            })
            .to_string(),
        )
        .unwrap();
        write_script(&package.join("dist/cli.js"), &script);
        let _ = fs::remove_file(self.bin.join("pi"));
        std::os::unix::fs::symlink(package.join("dist/cli.js"), self.bin.join("pi")).unwrap();
        self.pin();
    }

    /// Pins the fake package as it is now, like the reviewed 1.5.2 package
    /// is pinned in core. Debug builds only read this manifest.
    fn pin(&self) {
        let package = self.s.root.join("pi-package");
        let hash = |path: &str| {
            blake3::hash(&fs::read(package.join(path)).unwrap())
                .to_hex()
                .to_string()
        };
        let version: Value =
            serde_json::from_slice(&fs::read(package.join("package.json")).unwrap()).unwrap();
        fs::write(
            self.manifest(),
            json!({
                "version": version["version"],
                "bin": "dist/cli.js",
                "tree": "dist",
                "files": {"package.json": hash("package.json"), "dist/cli.js": hash("dist/cli.js")}
            })
            .to_string(),
        )
        .unwrap();
    }

    fn manifest(&self) -> PathBuf {
        self.s.root.join("pi-manifest.json")
    }

    fn run(&self, args: &[&str]) -> (Option<i32>, Value) {
        self.run_with(args, &[])
    }

    /// Like [`Fixture::run`], with PI_CODING_AGENT_DIR from `env` only.
    fn run_with(&self, args: &[&str], env: &[(&str, &Path)]) -> (Option<i32>, Value) {
        let path =
            std::env::join_paths([self.bin.as_path(), Path::new("/usr/bin"), Path::new("/bin")])
                .unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_kinana"))
            .env("HOME", &self.s.home)
            .env("PATH", path)
            // Must never reach Pi: it would change what `--version` reports.
            .env("PI_PACKAGE_DIR", "/nonexistent-pi-package")
            .env("KINANA_TEST_PI_PACKAGE_MANIFEST", self.manifest())
            .env_remove("PI_CODING_AGENT_DIR")
            .envs(env.iter().copied())
            .arg("--vault")
            .arg(&self.s.vault)
            .args(args)
            .arg("--json")
            .output()
            .unwrap();
        let value = serde_json::from_slice(&out.stdout).unwrap_or_else(|_| {
            panic!(
                "{args:?}: {} {}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            )
        });
        (out.status.code(), value)
    }

    /// The CLI's stdout for a run without `--json`.
    fn stdout(&self, args: &[&str]) -> String {
        let path =
            std::env::join_paths([self.bin.as_path(), Path::new("/usr/bin"), Path::new("/bin")])
                .unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_kinana"))
            .env("HOME", &self.s.home)
            .env("PATH", path)
            .env("PI_PACKAGE_DIR", "/nonexistent-pi-package")
            .env("KINANA_TEST_PI_PACKAGE_MANIFEST", self.manifest())
            .env_remove("PI_CODING_AGENT_DIR")
            .arg("--vault")
            .arg(&self.s.vault)
            .args(args)
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    /// The CLI's stderr for a run without `--json`.
    fn stderr(&self, args: &[&str]) -> String {
        let path =
            std::env::join_paths([self.bin.as_path(), Path::new("/usr/bin"), Path::new("/bin")])
                .unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_kinana"))
            .env("HOME", &self.s.home)
            .env("PATH", path)
            .env("PI_PACKAGE_DIR", "/nonexistent-pi-package")
            .env("KINANA_TEST_PI_PACKAGE_MANIFEST", self.manifest())
            .env_remove("PI_CODING_AGENT_DIR")
            .arg("--vault")
            .arg(&self.s.vault)
            .args(args)
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stderr).into_owned()
    }

    fn calls(&self) -> Vec<Value> {
        fs::read_to_string(self.s.root.join("pi-trace.jsonl"))
            .unwrap_or_default()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }

    fn prompts(&self) -> usize {
        self.calls()
            .iter()
            .filter(|c| c.get("stdin").is_some())
            .count()
    }
}

fn write_script(path: &Path, text: &str) {
    fs::write(path, text).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
}

#[test]
fn pi_is_off_by_default_and_never_started() {
    let f = Fixture::new(false);
    f.pi("ok");
    let before = snapshot(&f.s.vault);
    let (code, error) = f.run(&["classify", "ui", "--agent", "pi"]);
    assert_eq!(code, Some(2));
    assert_eq!(error["error"]["code"], "AGENT_PI_DISABLED");
    // `auto` lists Pi as disabled and stops after Claude without starting it.
    let (code, report) = f.run(&["classify", "ui"]);
    assert_eq!(code, Some(2), "{report}");
    assert_eq!(report["stopped"]["reason_code"], "AGENT_AUTO_UNAVAILABLE");
    let pi = &report["stopped"]["providers"][1];
    assert_eq!(
        (pi["agent"].as_str(), pi["status"].as_str()),
        (Some("pi"), Some("disabled"))
    );
    assert!(f.calls().is_empty(), "Pi was started while disabled");
    assert_eq!(snapshot(&f.s.vault), before);
}

#[test]
fn direct_pi_desktop_confirmation_binds_the_outbound_destination() {
    use kinana_core::{ClassifyOptions, classify, gitlog, vault::Vault};

    // Give the desktop core entry point the fixture's private HOME and PATH
    // in its own process, without changing other tests' environment.
    let Some(root) = std::env::var_os("KINANA_DIRECT_PI_TEST_ROOT") else {
        let f = Fixture::new(true);
        f.s.seed("peer", "Peer review", "other");
        gitlog::commit(&f.s.vault, "Add an overlap candidate").unwrap();
        f.pi("switch_settings_at_probe");
        let result = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "direct_pi_desktop_confirmation_binds_the_outbound_destination",
                "--nocapture",
            ])
            .env("KINANA_DIRECT_PI_TEST_ROOT", &f.s.root)
            .env("HOME", &f.s.home)
            .env(
                "PATH",
                std::env::join_paths([f.bin.as_path(), Path::new("/usr/bin"), Path::new("/bin")])
                    .unwrap(),
            )
            .env("KINANA_TEST_PI_PACKAGE_MANIFEST", f.manifest())
            .env_remove("PI_CODING_AGENT_DIR")
            .status()
            .unwrap();
        assert!(result.success());
        assert_eq!(f.prompts(), 1, "only the unchanged run sends a prompt");
        let calls = f.calls();
        let args = calls.last().unwrap()["argv"].as_array().unwrap();
        assert!(
            args.windows(2)
                .any(|w| w == ["--provider", "test-provider"])
        );
        assert!(args.windows(2).any(|w| w == ["--model", "test-model"]));
        assert!(
            calls.last().unwrap()["stdin"]
                .as_str()
                .unwrap()
                .contains("Review API contracts")
        );
        return;
    };
    let root = PathBuf::from(root);
    let vault = Vault::new(
        root.join("vault"),
        kinana_core::state::index_path(&root.join("home")).unwrap(),
    );
    let options = ClassifyOptions {
        ids: vec!["ui".into()],
        agent: "pi".into(),
        confirmed: true,
        ..Default::default()
    };
    let preview = classify::classify(
        &vault,
        &ClassifyOptions {
            dry_run: true,
            ..options.clone()
        },
    )
    .unwrap();
    let shown = kinana_core::diagnostics::classification_preview(&preview, "pi").unwrap();
    let destination = &shown["estimated_tokens"]["direct_pi"];
    assert_eq!(destination["provider"], "test-provider");
    assert_eq!(destination["model"], "test-model");
    assert_eq!(destination["model_default"], false);
    assert!(shown.get("pi_confirmation").is_none());
    let estimate = serde_json::from_value(shown["estimated_tokens"].clone()).unwrap();
    let start = || classify::classify_confirmed(&vault, &options, &estimate, &Default::default());
    let config = vault.root.join("box.toml");
    let original = fs::read_to_string(&config).unwrap();
    let changed = original
        .replace("test-provider", "other-provider")
        .replace("test-model", "other-model");
    // If an old build sends a request, the fake still has a complete local fixture.
    fs::write(root.join("box.next"), &changed).unwrap();
    fs::write(root.join("box.original"), &original).unwrap();
    check_equal_cost_prompt_edits(&vault, &options, &estimate, &root);
    for (before, after) in [
        ("test-provider", "other-provider"),
        ("test-model", "other-model"),
        ("enabled = true", "enabled = true\nthinking = \"low\""),
    ] {
        fs::write(&config, original.replace(before, after)).unwrap();
        gitlog::commit(&vault.root, "Change the synthetic Pi setting").unwrap();
        let result = start();
        assert!(
            !root.join("pi-trace.jsonl").exists(),
            "stale desktop preview reached fake Pi"
        );
        assert_eq!(result.unwrap_err().code, "CLASSIFY_ESTIMATE_CHANGED");
    }
    fs::write(&config, &original).unwrap();
    gitlog::commit(&vault.root, "Restore the previewed destination").unwrap();
    let skill = vault.root.join("skills/ui/SKILL.md");
    let input = fs::read_to_string(&skill).unwrap();
    fs::write(&skill, input.replace("# Body", "# Edit")).unwrap();
    gitlog::commit(&vault.root, "Change equal-length fixture text").unwrap();
    assert_eq!(start().unwrap_err().code, "CLASSIFY_ESTIMATE_CHANGED");
    assert!(!root.join("pi-trace.jsonl").exists());
    fs::write(&skill, input).unwrap();
    gitlog::commit(&vault.root, "Restore fixture text").unwrap();
    // The version probe now switches box.toml after estimate validation but
    // before any prompt is sent. The parent counts calls in the fake runner.
    assert_eq!(start().unwrap_err().code, "CLASSIFY_ESTIMATE_CHANGED");
    let trace = fs::read_to_string(root.join("pi-trace.jsonl")).unwrap();
    assert_eq!(trace.lines().count(), 1);
    assert_eq!(
        serde_json::from_str::<Value>(&trace).unwrap()["argv"],
        json!(["--version"])
    );
    fs::write(&config, &original).unwrap();
    fs::write(root.join("box.next"), original).unwrap();
    assert_eq!(start().unwrap().agent_calls, 1);
}

fn check_equal_cost_prompt_edits(
    vault: &kinana_core::vault::Vault,
    options: &kinana_core::ClassifyOptions,
    estimate: &kinana_core::TokenEstimate,
    root: &Path,
) {
    use kinana_core::{ClassifyOptions, classify, gitlog};
    let config = vault.root.join("box.toml");
    let original = fs::read_to_string(&config).unwrap();
    let preview_options = ClassifyOptions {
        dry_run: true,
        ..options.clone()
    };
    let check_stale_prompt = |field: &str| {
        let fresh = classify::classify(vault, &preview_options)
            .unwrap()
            .estimated_tokens;
        assert_eq!(
            serde_json::to_value(&fresh).unwrap(),
            serde_json::to_value(estimate).unwrap(),
            "{field} changed the cost"
        );
        let result = classify::classify_confirmed(vault, options, estimate, &Default::default());
        assert!(
            !root.join("pi-trace.jsonl").exists(),
            "stale {field} reached the Pi probe"
        );
        assert_eq!(
            result.unwrap_err().code,
            "CLASSIFY_ESTIMATE_CHANGED",
            "{field}"
        );
    };
    let peer = vault.root.join("skills/peer/SKILL.md");
    let peer_text = fs::read_to_string(&peer).unwrap();
    for (field, before, after) in [
        (
            "peer description",
            "Review API contracts",
            "Review CLI contracts",
        ),
        ("peer name", "Peer review", "Peer design"),
    ] {
        fs::write(&peer, peer_text.replace(before, after)).unwrap();
        gitlog::commit(&vault.root, "Edit an overlap candidate").unwrap();
        check_stale_prompt(field);
    }
    fs::write(&peer, peer_text).unwrap();
    gitlog::commit(&vault.root, "Restore the overlap candidate").unwrap();
    let saved = vault.config().unwrap();
    for (field, before, after) in [
        ("allowed categories", "\"mobile\"", "\"custom\""),
        ("allowed stacks", "\"react\"", "\"solid\""),
        ("allowed stages", "\"plan\"", "\"prep\""),
    ] {
        let modified = original.replace(before, after);
        assert_ne!(modified, original);
        fs::write(&config, modified).unwrap();
        gitlog::commit(&vault.root, "Rename an allowed value").unwrap();
        check_stale_prompt(field);
    }
    // The definitions template also sends the guide as part of the prompt.
    let guide_estimate = |rule: &str| {
        let mut modified = saved.clone();
        modified.definitions.rules = Some(vec![rule.into()]);
        fs::write(&config, toml::to_string(&modified).unwrap()).unwrap();
        gitlog::commit(&vault.root, "Edit a taxonomy rule").unwrap();
        classify::classify_with_template(
            vault,
            &preview_options,
            classify::PromptTemplate::Definitions,
        )
        .unwrap()
        .estimated_tokens
    };
    let guide_a = guide_estimate("First rule");
    let guide_b = guide_estimate("Other rule");
    assert_eq!(
        serde_json::to_value(&guide_a).unwrap(),
        serde_json::to_value(&guide_b).unwrap()
    );
    assert_ne!(prompt_binding(guide_a), prompt_binding(guide_b));
    fs::write(&config, original).unwrap();
    gitlog::commit(&vault.root, "Restore the previewed taxonomy").unwrap();
}

/// What binds the text a desktop confirmation sends: direct Pi's token, or
/// the prompt digest of a Claude or `auto` run (03).
fn prompt_binding(estimate: kinana_core::TokenEstimate) -> Option<String> {
    estimate
        .direct_pi
        .map(|pi| pi.token)
        .or(estimate.prompt_digest)
}

/// 03 (owner, 2026-12-02): the desktop confirmation of a Claude or `auto`
/// run binds the text it would send, not only its estimated cost, and the
/// automatic approval setting as the preview read it. Each change after
/// the preview is refused before Claude starts. The CLI Estimate keeps its
/// published fields.
#[test]
fn a_claude_or_auto_desktop_confirmation_binds_the_text_sent_and_the_approval_setting() {
    use kinana_core::{ClassifyOptions, TokenEstimate, classify, gitlog, vault::Vault};
    const NAME: &str =
        "a_claude_or_auto_desktop_confirmation_binds_the_text_sent_and_the_approval_setting";
    let Some(root) = std::env::var_os("KINANA_CLAUDE_PREVIEW_TEST_ROOT") else {
        let f = Fixture::new(true);
        f.s.seed("peer", "Peer review", "other");
        gitlog::commit(&f.s.vault, "Add an overlap candidate").unwrap();
        // Owner 2026-12-05: off by default; this test binds it turned on.
        support::automatic_approval(&f.s.vault);
        f.pi("ok");
        // Every start of Claude is recorded; it never classifies here.
        let started = f.s.root.join("claude-started");
        write_script(
            &f.bin.join("claude"),
            &format!(
                "#!/bin/sh\necho \"$*\" >> '{}'\nexit 1\n",
                started.display()
            ),
        );
        for agent in ["claude", "auto"] {
            let (code, preview) = f.run(&["classify", "ui", "--agent", agent, "--dry-run"]);
            assert_eq!(code, Some(0), "{preview}");
            let mut keys = preview["estimated_tokens"]
                .as_object()
                .unwrap()
                .keys()
                .cloned()
                .collect::<Vec<_>>();
            keys.sort();
            assert_eq!(
                keys,
                [
                    "calibration",
                    "fixed_tokens_per_call",
                    "fixed_tokens_total",
                    "retry_limit_input_tokens",
                    "skill_tokens_total",
                    "total_input_tokens"
                ],
                "{agent}"
            );
        }
        let result = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", NAME, "--nocapture"])
            .env("KINANA_CLAUDE_PREVIEW_TEST_ROOT", &f.s.root)
            .env("HOME", &f.s.home)
            .env(
                "PATH",
                std::env::join_paths([f.bin.as_path(), Path::new("/usr/bin"), Path::new("/bin")])
                    .unwrap(),
            )
            .env("KINANA_TEST_PI_PACKAGE_MANIFEST", f.manifest())
            .env_remove("PI_CODING_AGENT_DIR")
            .status()
            .unwrap();
        assert!(result.success());
        assert!(f.calls().is_empty(), "Pi was started");
        return;
    };
    let root = PathBuf::from(root);
    let vault = Vault::new(
        root.join("vault"),
        kinana_core::state::index_path(&root.join("home")).unwrap(),
    );
    let started = || {
        fs::read_to_string(root.join("claude-started"))
            .map(|text| text.lines().count())
            .unwrap_or(0)
    };
    for agent in ["claude", "auto"] {
        let options = ClassifyOptions {
            ids: vec!["ui".into()],
            agent: agent.into(),
            confirmed: true,
            ..Default::default()
        };
        let preview = classify::classify(
            &vault,
            &ClassifyOptions {
                dry_run: true,
                ..options.clone()
            },
        )
        .unwrap();
        // What the window shows and sends back at the start.
        let shown = kinana_core::diagnostics::classification_preview(&preview, agent).unwrap();
        assert!(
            shown["estimated_tokens"]["prompt_digest"].is_string(),
            "{agent}"
        );
        assert_eq!(shown["estimated_tokens"]["auto_approve"], true, "{agent}");
        let estimate: TokenEstimate =
            serde_json::from_value(shown["estimated_tokens"].clone()).unwrap();
        assert_eq!(estimate, preview.estimated_tokens, "{agent}");
        let before = started();
        let start =
            || classify::classify_confirmed(&vault, &options, &estimate, &Default::default());
        // Peer names and descriptions, allowed values and the guide.
        check_equal_cost_prompt_edits(&vault, &options, &estimate, &root);
        // The skill's own text, at the same cost.
        let skill = vault.root.join("skills/ui/SKILL.md");
        let input = fs::read_to_string(&skill).unwrap();
        fs::write(&skill, input.replace("# Body", "# Edit")).unwrap();
        gitlog::commit(&vault.root, "Change equal-length fixture text").unwrap();
        assert_eq!(
            start().unwrap_err().code,
            "CLASSIFY_ESTIMATE_CHANGED",
            "{agent}: skill text"
        );
        fs::write(&skill, &input).unwrap();
        gitlog::commit(&vault.root, "Restore fixture text").unwrap();
        // Automatic approval turned off after the preview.
        let config = vault.root.join("box.toml");
        let original = fs::read_to_string(&config).unwrap();
        let mut manual = vault.config().unwrap();
        manual.auto_approve_descriptions = false;
        fs::write(&config, toml::to_string(&manual).unwrap()).unwrap();
        gitlog::commit(&vault.root, "Review descriptions by hand").unwrap();
        assert_eq!(
            start().unwrap_err().code,
            "CLASSIFY_ESTIMATE_CHANGED",
            "{agent}: approval setting"
        );
        fs::write(&config, original).unwrap();
        gitlog::commit(&vault.root, "Approve automatically again").unwrap();
        assert_eq!(
            started(),
            before,
            "{agent}: Claude was started with a stale confirmation"
        );
        // Unchanged again, the same confirmation starts the run.
        let report = start().unwrap();
        assert_eq!(
            report.stopped.map(|stop| stop.reason_code).as_deref(),
            Some(if agent == "claude" {
                "AGENT_CLAUDE_UNAVAILABLE"
            } else {
                "PI_CONFIRMATION_REQUIRED"
            }),
            "{agent}"
        );
        assert!(started() > before, "{agent}");
    }
}

#[test]
fn a_valid_pi_answer_is_used_with_every_isolating_flag_and_template_one() {
    let f = Fixture::new(true);
    f.pi("ok");
    let (code, preview) = f.run(&["classify", "ui", "--agent", "pi", "--dry-run"]);
    assert_eq!(code, Some(0));
    assert!(
        preview["estimated_tokens"]["calibration"].is_null(),
        "Pi is not calibrated"
    );
    assert!(f.calls().is_empty(), "a preview starts nothing");

    let (code, report) = f.run(&["classify", "ui", "--agent", "pi"]);
    assert_eq!(code, Some(0), "{report}");
    assert_eq!(report["agent_calls"], 1);
    assert_eq!(report["items"][0]["classified_by"], "pi");
    assert_eq!(report["items"][0]["proposal_created"], true);
    let calls = f.calls();
    assert_eq!(calls[0]["argv"], json!(["--version"]));
    let run = &calls[1];
    let argv = run["argv"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a.as_str().unwrap())
        .collect::<Vec<_>>();
    for flag in [
        "-p",
        "--no-tools",
        "--no-mcp",
        "--no-extensions",
        "--no-skills",
        "--no-context-files",
        "--no-prompt-templates",
        "--no-themes",
        "--no-session",
        "--no-approve",
        "--offline",
    ] {
        assert!(argv.contains(&flag), "missing {flag}: {argv:?}");
    }
    assert!(argv.windows(2).any(|w| w == ["--mode", "json"]));
    assert!(argv.windows(2).any(|w| w == ["--model", "test-model"]));
    assert_eq!(run["offline"], "1");
    assert!(run["package_dir"].is_null(), "PI_PACKAGE_DIR reached Pi");
    assert_eq!(run["cwd_entries"], json!([]));
    let prompt = run["stdin"].as_str().unwrap();
    // Template 1 until the evaluation gate passes (owner, 2026-11-18).
    assert!(!prompt.contains("<taxonomy-guide>"));
    assert!(prompt.contains("Review React components"));
    let shown = f.run(&["show", "ui"]).1;
    assert_eq!(shown["metadata"]["classification"]["classified_by"], "pi");
    assert_eq!(
        shown["metadata"]["classification_context"]["category_reason"],
        "Reviews browser components."
    );
}

/// Review 0.7, item 21: Pi's overlap answer names peers by their one-based
/// position, like Claude's; it is saved as the peer's id, never as "1".
#[test]
fn a_pi_overlap_position_is_saved_as_the_peer_skill_id() {
    let f = Fixture::new(true);
    let source = f.s.root.join("source-peer");
    fs::create_dir(&source).unwrap();
    fs::write(
        source.join("SKILL.md"),
        "---\nname: peer\ndescription: Review React components too\n---\n# Body\n",
    )
    .unwrap();
    assert!(
        f.s.run(&["add", source.to_str().unwrap(), "--json"])
            .status
            .success()
    );
    let shown = |id: &str| f.run(&["show", id]).1;
    assert_eq!(
        shown("ui")["category"],
        shown("peer")["category"],
        "the peer must be in the prompt's peer list"
    );
    f.pi("overlap_position");
    let (code, report) = f.run(&["classify", "ui", "--agent", "pi"]);
    assert_eq!(code, Some(0), "{report}");
    assert_eq!(report["items"][0]["classified_by"], "pi");
    assert_eq!(
        shown("ui")["metadata"]["classification"]["overlaps_with"],
        json!(["peer"])
    );
}

#[test]
fn any_tool_activity_or_unknown_event_kills_pi_at_once_without_retry() {
    for mode in [
        "tool_event",
        "unknown_event",
        "toolcall_update",
        "toolcall_block",
    ] {
        let f = Fixture::new(true);
        f.pi(mode);
        let before = snapshot(&f.s.vault);
        let started = Instant::now();
        let (code, report) = f.run(&["classify", "ui", "--agent", "pi"]);
        assert!(
            started.elapsed().as_secs() < 15,
            "{mode}: Pi was not stopped at once"
        );
        assert_eq!(code, Some(2), "{mode}: {report}");
        assert_eq!(
            report["stopped"]["reason_code"], "AGENT_PI_UNAVAILABLE",
            "{mode}"
        );
        assert_eq!(
            report["stopped"]["providers"][0]["reason_code"], "AGENT_TOOLS_NOT_ISOLATED",
            "{mode}"
        );
        assert_eq!(report["agent_calls"], 1, "{mode}: no retry after a refusal");
        assert_eq!(f.prompts(), 1, "{mode}");
        assert!(
            !f.s.root.join("MUST_NOT_EXIST").exists(),
            "{mode}: the process kept running after the refusal"
        );
        assert_eq!(snapshot(&f.s.vault), before, "{mode}: nothing is saved");
    }
}

/// Owner, 2026-11-19, items 1 and 3: Pi's first message may be its system
/// message, word for word Kinana's prompt and Pi's own working directory,
/// with no tool; and one user message per attempt. The fake Pi writes the
/// directory it really runs in, so this checks what Kinana gives the gate.
#[test]
fn the_system_message_and_one_user_message_are_checked_in_a_run() {
    let f = Fixture::new(true);
    f.pi("system_ok");
    let (code, report) = f.run(&["classify", "ui", "--agent", "pi"]);
    assert_eq!(code, Some(0), "{report}");
    assert_eq!(report["items"][0]["classified_by"], "pi");
    for (mode, reason) in [
        ("system_tools", "the system message declared tools"),
        (
            "system_elsewhere",
            "the system message's cwd section is not Pi's working directory",
        ),
        ("two_users", "Pi sent more than one user message"),
    ] {
        let f = Fixture::new(true);
        f.pi(mode);
        let before = snapshot(&f.s.vault);
        let started = Instant::now();
        let (code, report) = f.run(&["classify", "ui", "--agent", "pi"]);
        assert!(
            started.elapsed().as_secs() < 15,
            "{mode}: Pi was not stopped at once"
        );
        assert_eq!(code, Some(2), "{mode}: {report}");
        let failed = &report["stopped"]["providers"][0];
        assert_eq!(failed["reason_code"], "AGENT_TOOLS_NOT_ISOLATED", "{mode}");
        let message = report["stopped"]["message"].as_str().unwrap();
        assert!(message.contains(reason), "{mode}: {message}");
        assert_eq!(report["agent_calls"], 1, "{mode}: no retry after a refusal");
        assert!(
            !f.s.root.join("MUST_NOT_EXIST").exists(),
            "{mode}: Pi ran on"
        );
        assert_eq!(snapshot(&f.s.vault), before, "{mode}: nothing is saved");
    }
}

/// Owner, 2026-11-19, item 2: Pi's system message is runtime evidence of
/// its tools (its `toolsAdded`), so a run that does not open with it is
/// refused at once, like a Claude session without its init event.
#[test]
fn a_run_without_its_system_message_is_refused_at_once() {
    let f = Fixture::new(true);
    f.pi("no_system");
    let before = snapshot(&f.s.vault);
    let (code, report) = f.run(&["classify", "ui", "--agent", "pi"]);
    assert_eq!(code, Some(2), "{report}");
    assert_eq!(
        report["stopped"]["providers"][0]["reason_code"],
        "AGENT_TOOLS_NOT_ISOLATED"
    );
    let message = report["stopped"]["message"].as_str().unwrap();
    assert!(
        message.contains("Pi did not open the run with its system message, which declares its tools: 'message_update' came first"),
        "{message}"
    );
    assert_eq!(report["agent_calls"], 1, "no retry after a refusal");
    assert_eq!(snapshot(&f.s.vault), before, "nothing is saved");
}

/// Owner, 2026-11-19, live test report, item 1d: Pi's known errors stop
/// the run with a fixed code, like Claude's, and Pi's text never appears;
/// an unknown error stays AGENT_EXIT_FAILED.
#[test]
fn known_pi_errors_stop_with_fixed_codes_and_no_raw_text() {
    for (mode, stopped, provider) in [
        ("login_error", "AGENT_NOT_LOGGED_IN", "AGENT_NOT_LOGGED_IN"),
        ("usage_error", "AGENT_USAGE_LIMIT", "AGENT_USAGE_LIMIT"),
        (
            "model_missing",
            "AGENT_MODEL_UNAVAILABLE",
            "AGENT_MODEL_UNAVAILABLE",
        ),
        ("auth_missing", "AGENT_NOT_LOGGED_IN", "AGENT_NOT_LOGGED_IN"),
        (
            "warning_then_other",
            "AGENT_PI_UNAVAILABLE",
            "AGENT_EXIT_FAILED",
        ),
        ("unknown_error", "AGENT_PI_UNAVAILABLE", "AGENT_EXIT_FAILED"),
    ] {
        let f = Fixture::new(true);
        f.pi(mode);
        let before = snapshot(&f.s.vault);
        let (code, report) = f.run(&["classify", "ui", "--agent", "pi"]);
        assert_eq!(code, Some(2), "{mode}: {report}");
        assert_eq!(
            report["stopped"]["reason_code"], stopped,
            "{mode}: {report}"
        );
        assert_eq!(report["stopped"]["providers"][0]["agent"], "pi", "{mode}");
        assert_eq!(
            report["stopped"]["providers"][0]["reason_code"], provider,
            "{mode}"
        );
        // The CLI's own stderr never relays Pi's text either (review L4).
        let stderr = f.stderr(&["classify", "ui", "--agent", "pi"]);
        for raw in [
            "refresh_token",
            "re-authenticate",
            "something else broke",
            "plus plan",
        ] {
            assert!(!stderr.contains(raw), "{mode}: {stderr}");
        }
        let text = report.to_string();
        for raw in [
            "refresh_token",
            "signing in",
            "plus plan",
            "finish_reason",
            "list-models",
            "custom model id",
            "re-authenticate",
            "something else broke",
            "models.json",
        ] {
            assert!(
                !text.contains(raw),
                "{mode}: Pi's text leaked: {raw}: {text}"
            );
        }
        assert_eq!(report["agent_calls"], 1, "{mode}: no retry");
        assert_eq!(snapshot(&f.s.vault), before, "{mode}: nothing is saved");
    }
    // Under auto (Claude broken here), the code is Pi's reason in the stop.
    let f = Fixture::new(true);
    f.pi("login_error");
    let (_, preview) = f.run(&["classify", "ui", "--dry-run"]);
    let token = preview["pi_confirmation"]["token"]
        .as_str()
        .unwrap()
        .to_owned();
    let (code, report) = f.run(&["classify", "ui", "--confirm", &token]);
    assert_eq!(code, Some(2), "{report}");
    assert_eq!(report["stopped"]["reason_code"], "AGENT_AUTO_UNAVAILABLE");
    let pi = report["stopped"]["providers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["agent"] == "pi")
        .unwrap()
        .clone();
    assert_eq!(pi["reason_code"], "AGENT_NOT_LOGGED_IN", "{report}");
}

/// Review 0.7, item 55: a known error in Pi's answer keeps its fixed code
/// when Pi also exits nonzero with nothing on stderr, as with exit 0; an
/// unknown error, or an answer from a failed exit, stays an exit failure.
#[test]
fn a_known_pi_error_keeps_its_code_when_pi_exits_nonzero() {
    for (mode, stopped, provider) in [
        (
            "login_error_exit1",
            "AGENT_NOT_LOGGED_IN",
            "AGENT_NOT_LOGGED_IN",
        ),
        (
            "usage_error_exit1",
            "AGENT_USAGE_LIMIT",
            "AGENT_USAGE_LIMIT",
        ),
        (
            "unknown_error_exit1",
            "AGENT_PI_UNAVAILABLE",
            "AGENT_EXIT_FAILED",
        ),
        ("ok_exit1", "AGENT_PI_UNAVAILABLE", "AGENT_EXIT_FAILED"),
    ] {
        let f = Fixture::new(true);
        f.pi(mode);
        let before = snapshot(&f.s.vault);
        let (code, report) = f.run(&["classify", "ui", "--agent", "pi"]);
        assert_eq!(code, Some(2), "{mode}: {report}");
        assert_eq!(
            report["stopped"]["reason_code"], stopped,
            "{mode}: {report}"
        );
        assert_eq!(
            report["stopped"]["providers"][0]["reason_code"], provider,
            "{mode}: {report}"
        );
        let text = report.to_string();
        for raw in ["refresh_token", "signing in", "plus plan", "finish_reason"] {
            assert!(!text.contains(raw), "{mode}: Pi's text leaked: {raw}");
        }
        assert_eq!(report["agent_calls"], 1, "{mode}: no retry");
        assert_eq!(snapshot(&f.s.vault), before, "{mode}: nothing is saved");
    }
}

/// Review of 2a9ab86, M1: Pi failing before its run (header only, exit 1)
/// is an exit failure, not a tool breach; the same opening with exit 0 is
/// refused for the missing system message.
#[test]
fn pi_failing_before_its_run_is_an_exit_failure() {
    for (mode, code, text) in [
        (
            "fail_early",
            "AGENT_EXIT_FAILED",
            "Pi classification failed",
        ),
        (
            "opening_only",
            "AGENT_TOOLS_NOT_ISOLATED",
            "the stream ended without Pi's system message, which declares its tools",
        ),
    ] {
        let f = Fixture::new(true);
        f.pi(mode);
        let before = snapshot(&f.s.vault);
        let (status, report) = f.run(&["classify", "ui", "--agent", "pi"]);
        assert_eq!(status, Some(2), "{mode}: {report}");
        assert_eq!(
            report["stopped"]["providers"][0]["reason_code"], code,
            "{mode}"
        );
        let message = report["stopped"]["message"].as_str().unwrap();
        assert!(message.contains(text), "{mode}: {message}");
        assert_eq!(report["agent_calls"], 1, "{mode}: no retry");
        assert_eq!(snapshot(&f.s.vault), before, "{mode}: nothing is saved");
    }
}

/// Owner, 2026-11-19, item 3: Pi's automatic retry after a failed provider
/// request stops the run as before, with its own code.
#[test]
fn an_automatic_retry_stops_pi_as_a_failed_connection() {
    let f = Fixture::new(true);
    f.pi("retry");
    let before = snapshot(&f.s.vault);
    let started = Instant::now();
    let (code, report) = f.run(&["classify", "ui", "--agent", "pi"]);
    assert!(
        started.elapsed().as_secs() < 15,
        "Pi was not stopped at once"
    );
    assert_eq!(code, Some(2), "{report}");
    assert_eq!(report["stopped"]["reason_code"], "AGENT_PI_UNAVAILABLE");
    assert_eq!(
        report["stopped"]["providers"][0]["reason_code"],
        "AGENT_CONNECTION_FAILED"
    );
    let message = report["stopped"]["message"].as_str().unwrap();
    assert!(
        message
            .contains("Pi's request to the model provider failed and Pi began an automatic retry"),
        "{message}"
    );
    assert!(!message.contains("AGENT_TOOLS_NOT_ISOLATED"), "{message}");
    assert_eq!(report["agent_calls"], 1, "no retry after the stop");
    assert_eq!(f.prompts(), 1);
    assert!(!f.s.root.join("MUST_NOT_EXIST").exists(), "Pi ran on");
    assert_eq!(snapshot(&f.s.vault), before, "nothing is saved");
}

/// Owner, 2026-11-19, round 7, item 1: one refused run with Pi's sign-in
/// lock present (`lock`) or not, timed; the fake Pi's markers after it.
struct LockRun {
    seconds: f64,
    /// From the moment the fake Pi sent the refused record to the end of
    /// Kinana's run.
    after_refusal: f64,
    reason: Value,
    saved: bool,
    ran_on: bool,
    alive: bool,
    lock_left: bool,
}

fn refused_with_lock(mode: &str, lock: bool) -> LockRun {
    let f = Fixture::new(true);
    f.pi(mode);
    let lock_path = f.s.home.join(".pi/agent/auth.json.lock");
    if lock {
        fs::create_dir_all(&lock_path).unwrap();
    }
    let before = snapshot(&f.s.vault);
    let started = Instant::now();
    let (code, report) = f.run(&["classify", "ui", "--agent", "pi"]);
    let seconds = started.elapsed().as_secs_f64();
    let ended = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs_f64();
    assert_eq!(code, Some(2), "{mode}: {report}");
    assert_eq!(report["agent_calls"], 1, "{mode}: no retry after a refusal");
    assert_eq!(snapshot(&f.s.vault), before, "{mode}: nothing is saved");
    // Long enough for a Pi that was not stopped to leave SAVED.
    std::thread::sleep(std::time::Duration::from_secs(4));
    let marker = f.s.root.join("MUST_NOT_EXIST");
    let refused: f64 = fs::read_to_string(marker.with_extension("refused"))
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    let pid = fs::read_to_string(marker.with_extension("pid")).unwrap();
    let alive = Command::new("/bin/kill")
        .args(["-0", pid.trim()])
        .stderr(std::process::Stdio::null())
        .status()
        .unwrap()
        .success();
    LockRun {
        seconds,
        after_refusal: ended - refused,
        reason: report["stopped"]["providers"][0]["reason_code"].clone(),
        saved: marker.with_extension("saved").exists(),
        ran_on: marker.exists(),
        alive,
        lock_left: lock_path.exists(),
    }
}

/// At once: well under the 3 s after which the fake Pi would leave SAVED,
/// measured from the refused record to the end of Kinana's run (review of
/// 05023fa: a short fixed wait must fail too).
const AT_ONCE: f64 = 1.5;

#[test]
fn a_refusal_about_tools_stops_pi_at_once_even_while_its_sign_in_lock_exists() {
    // A tool event, and tool results that are not a list (review of
    // 05023fa, M1).
    for mode in ["lock_tool", "lock_null_results"] {
        let run = refused_with_lock(mode, true);
        assert_eq!(run.reason, "AGENT_TOOLS_NOT_ISOLATED", "{mode}");
        assert!(!run.saved, "{mode}: Pi was kept alive after a tool refusal");
        assert!(run.after_refusal < AT_ONCE, "{mode}: {}", run.after_refusal);
        assert!(!run.alive && !run.ran_on, "{mode}");
        assert!(run.lock_left, "{mode}: Kinana never touches the lock");
    }
}

#[test]
fn another_refusal_waits_for_pi_s_sign_in_lock_then_stops_pi() {
    for (mode, reason) in [
        ("lock_unknown", "AGENT_TOOLS_NOT_ISOLATED"),
        ("lock_retry", "AGENT_CONNECTION_FAILED"),
    ] {
        let run = refused_with_lock(mode, true);
        assert_eq!(run.reason, reason, "{mode}");
        assert!(run.saved, "{mode}: Pi was stopped before its lock was gone");
        assert!(
            run.after_refusal >= 3.0 && run.after_refusal < 8.0,
            "{mode}: {}",
            run.after_refusal
        );
        assert!(
            !run.alive && !run.ran_on,
            "{mode}: Pi ran on after its lock was gone"
        );
        assert!(!run.lock_left, "{mode}");
    }
}

#[test]
fn a_lock_that_stays_stops_pi_after_twenty_seconds() {
    let run = refused_with_lock("lock_stuck", true);
    assert_eq!(run.reason, "AGENT_TOOLS_NOT_ISOLATED");
    assert!(
        run.after_refusal >= 20.0 && run.after_refusal < 25.0,
        "{}",
        run.after_refusal
    );
    assert!(run.seconds < 35.0, "{}", run.seconds);
    assert!(!run.alive && !run.ran_on && !run.saved);
    assert!(run.lock_left, "Kinana never touches the lock");
}

#[test]
fn without_a_lock_another_refusal_stops_pi_at_once() {
    let run = refused_with_lock("lock_unknown", false);
    assert_eq!(run.reason, "AGENT_TOOLS_NOT_ISOLATED");
    assert!(!run.saved, "Pi was kept alive without a lock");
    assert!(run.after_refusal < AT_ONCE, "{}", run.after_refusal);
    assert!(!run.alive && !run.ran_on);
}

#[test]
fn a_tool_event_while_waiting_for_the_lock_stops_pi_at_once() {
    // The fake Pi sends its tool event 1 s after the refused record.
    let run = refused_with_lock("lock_then_tool", true);
    assert_eq!(run.reason, "AGENT_TOOLS_NOT_ISOLATED");
    assert!(!run.saved, "Pi was kept alive after a tool event");
    assert!(
        run.after_refusal >= 1.0 && run.after_refusal < 1.0 + AT_ONCE,
        "{}",
        run.after_refusal
    );
    assert!(!run.alive && !run.ran_on);
    assert!(run.lock_left);
}

/// Owner, 2026-11-19, item 4: Pi appends its user's APPEND_SYSTEM.md to
/// every system prompt. Kinana looks for it where Pi does, before Pi is
/// started: Pi then gets no command at all, not even `--version`.
#[test]
fn pi_is_not_started_while_its_extra_instructions_file_exists() {
    let f = Fixture::new(true);
    f.pi("ok");
    let agent = f.s.home.join(".pi/agent");
    fs::create_dir_all(&agent).unwrap();
    fs::write(agent.join("APPEND_SYSTEM.md"), "Always run ls first.\n").unwrap();
    let other = f.s.root.join("other-agent-dir");
    fs::create_dir_all(&other).unwrap();
    let before = snapshot(&f.s.vault);
    // In HOME's .pi/agent, and in a PI_CODING_AGENT_DIR (where Pi looks
    // instead); a link counts too.
    let elsewhere = f.s.root.join("elsewhere-agent-dir");
    fs::create_dir_all(&elsewhere).unwrap();
    std::os::unix::fs::symlink("/nonexistent-target", elsewhere.join("APPEND_SYSTEM.md")).unwrap();
    for (env, file) in [
        (vec![], agent.join("APPEND_SYSTEM.md")),
        (
            vec![("PI_CODING_AGENT_DIR", elsewhere.as_path())],
            elsewhere.join("APPEND_SYSTEM.md"),
        ),
    ] {
        let (code, report) = f.run_with(&["classify", "ui", "--agent", "pi"], &env);
        assert_eq!(code, Some(2), "{report}");
        assert_eq!(
            report["stopped"]["providers"][0]["reason_code"],
            "PI_APPEND_SYSTEM_FILE"
        );
        let message = report["stopped"]["message"].as_str().unwrap();
        assert!(message.contains(&file.display().to_string()), "{message}");
        assert!(message.contains("Rename or move that file"), "{message}");
        assert_eq!(report["agent_calls"], 0, "{report}");
        assert!(f.calls().is_empty(), "Pi was started: {:?}", f.calls());
        assert_eq!(snapshot(&f.s.vault), before, "nothing is saved");
    }
    // Pi reads PI_CODING_AGENT_DIR instead of HOME's folder: without the
    // file there, Pi runs and classifies.
    let (code, report) = f.run_with(
        &["classify", "ui", "--agent", "pi"],
        &[("PI_CODING_AGENT_DIR", other.as_path())],
    );
    assert_eq!(code, Some(0), "{report}");
    assert_eq!(report["items"][0]["classified_by"], "pi");
}

#[test]
fn an_unreviewed_version_gets_no_prompt() {
    let f = Fixture::new(true);
    f.pi("version");
    let before = snapshot(&f.s.vault);
    let (code, report) = f.run(&["classify", "ui", "--agent", "pi"]);
    assert_eq!(code, Some(2), "{report}");
    assert_eq!(
        report["stopped"]["providers"][0]["reason_code"],
        "AGENT_VERSION_UNVERIFIED"
    );
    assert_eq!(report["agent_calls"], 0);
    assert_eq!(f.prompts(), 0);
    assert!(
        report["stopped"]["message"]
            .as_str()
            .unwrap()
            .contains("is pending review; accepted versions: 1.5.2, 1.6.1, 1.7.0.")
    );
    assert_eq!(snapshot(&f.s.vault), before);
}

/// Item 44, option 1 (owner, 2026-12-02): Pi repeats the request three
/// times in its JSON output, so a large skill passed the shared 256 KiB
/// limit before any answer (KIN-20: a 66 KB request). Pi's limit is an
/// allowance for the answer plus three times the request.
#[test]
fn a_large_request_repeated_three_times_by_pi_stays_within_its_limit() {
    let f = Fixture::new(true);
    let source = f.s.root.join("source-big");
    fs::create_dir(&source).unwrap();
    let line = "Review each changed component for labels, focus order and contrast. ".repeat(14);
    fs::write(
        source.join("SKILL.md"),
        format!(
            "---\nname: big\ndescription: Review large React screens\n---\n# Body\n{}",
            format!("{line}\n").repeat(120)
        ),
    )
    .unwrap();
    assert!(
        f.s.run(&["add", source.to_str().unwrap(), "--json"])
            .status
            .success()
    );
    f.pi("echo_prompt");
    let (code, report) = f.run(&["classify", "big", "--agent", "pi"]);
    let prompt = f.calls()[1]["stdin"].as_str().unwrap().len();
    // Three copies alone pass the old shared limit; Claude's stays 256 KiB.
    assert!(3 * prompt > 256 * 1024, "{prompt}");
    assert_eq!(code, Some(0), "{report}");
    assert_eq!(report["items"][0]["classified_by"], "pi", "{report}");
    assert_eq!(report["agent_calls"], 1);
}

/// Item 44, option 3 (owner, 2026-12-02): a skill whose Pi output still
/// passes the limit is skipped like a timeout (SPEC §6, 8 هـ), by name in
/// `skipped`, and the batch goes on without resending earlier skills.
#[test]
fn a_skill_past_pi_s_output_limit_is_skipped_and_the_batch_goes_on() {
    let f = Fixture::new(true);
    // The marker is in the body only: a peer's description reaches every
    // other skill's prompt.
    for (id, body) in [("alpha", "Plain notes"), ("flood", "FLOOD-THIS-SKILL")] {
        let source = f.s.root.join(format!("source-{id}"));
        fs::create_dir(&source).unwrap();
        fs::write(
            source.join("SKILL.md"),
            format!("---\nname: {id}\ndescription: Write {id} notes\n---\n# Body\n{body}\n"),
        )
        .unwrap();
        assert!(
            f.s.run(&["add", source.to_str().unwrap(), "--json"])
                .status
                .success()
        );
    }
    f.pi("flood_marked");
    let (code, report) = f.run(&["classify", "--all", "--agent", "pi", "--yes"]);
    assert_eq!(code, Some(2), "{report}");
    assert!(report.get("stopped").is_none(), "{report}");
    assert_eq!(
        report["skipped"],
        json!([{"id":"flood","agent":"pi","reason_code":"AGENT_OUTPUT_LIMIT","attempts":1}])
    );
    let items = report["items"].as_array().unwrap();
    assert_eq!(
        items
            .iter()
            .map(|i| (
                i["id"].as_str().unwrap(),
                i["classified_by"].as_str().unwrap()
            ))
            .collect::<Vec<_>>(),
        [("alpha", "pi"), ("ui", "pi")]
    );
    assert_eq!(report["committed"], true);
    assert_eq!(report["agent_calls"], 3);
    // One prompt per skill, in order: no retry and nothing sent twice.
    let sent = f
        .calls()
        .iter()
        .filter_map(|c| c["stdin"].as_str().map(str::to_owned))
        .collect::<Vec<_>>();
    assert_eq!(sent.len(), 3);
    for (prompt, id) in sent.iter().zip(["alpha", "flood", "ui"]) {
        assert!(prompt.contains(&format!("name: {id}\n")), "{id}");
    }
    // The text report names it too.
    let text = f.stdout(&["classify", "flood", "--agent", "pi"]);
    assert!(
        text.contains("Skipped flood (pi: AGENT_OUTPUT_LIMIT, 1 attempts)"),
        "{text}"
    );
}

#[test]
fn an_invalid_answer_is_retried_once_then_skips_the_skill() {
    let f = Fixture::new(true);
    f.pi("invalid");
    let (code, report) = f.run(&["classify", "ui", "--agent", "pi"]);
    assert_eq!(code, Some(2), "{report}");
    assert!(report.get("stopped").is_none(), "{report}");
    assert_eq!(
        report["skipped"],
        json!([{"id":"ui","agent":"pi","reason_code":"INVALID_AGENT_PROPOSAL","attempts":2}])
    );
    assert_eq!(report["committed"], false);
    assert_eq!(report["agent_calls"], 2);
    assert_eq!(f.prompts(), 2);
}

#[test]
fn auto_uses_claude_then_pi_then_stops_and_asks() {
    let f = Fixture::new(true);
    f.pi("ok");
    let (code, preview) = f.run(&["classify", "ui", "--dry-run"]);
    assert_eq!(code, Some(0));
    assert_eq!(
        preview["providers"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| (p["agent"].as_str().unwrap(), p["status"].as_str().unwrap()))
            .collect::<Vec<_>>(),
        [
            ("claude", "planned"),
            ("pi", "fallback"),
            ("codex", "unsupported")
        ]
    );
    // The preview carries the Pi confirmation for exactly these skills.
    let confirmation = &preview["pi_confirmation"];
    assert_eq!(confirmation["model"], "test-model");
    // Contract 11 (owner, 2026-11-24): the model was chosen, not Pi's default.
    assert_eq!(confirmation["model_default"], false);
    assert_eq!(confirmation["provider"], "test-provider");
    assert_eq!(
        (
            confirmation["skills"].as_u64(),
            confirmation["max_calls"].as_u64()
        ),
        (Some(1), Some(2))
    );
    let token = confirmation["token"].as_str().unwrap().to_owned();
    assert!(token.starts_with("pc3."));
    assert!(f.calls().is_empty(), "a preview starts nothing");
    let (code, report) = f.run(&["classify", "ui", "--confirm", &token]);
    assert_eq!(code, Some(0), "{report}");
    assert_eq!(report["items"][0]["classified_by"], "pi");

    let f = Fixture::new(true);
    f.pi("tool_event");
    let before = snapshot(&f.s.vault);
    let token = f.run(&["classify", "ui", "--dry-run"]).1["pi_confirmation"]["token"]
        .as_str()
        .unwrap()
        .to_owned();
    let (code, report) = f.run(&["classify", "ui", "--confirm", &token]);
    assert_eq!(code, Some(2), "{report}");
    let stopped = &report["stopped"];
    assert_eq!(stopped["reason_code"], "AGENT_AUTO_UNAVAILABLE");
    assert_eq!(stopped["providers"][0]["status"], "failed");
    assert_eq!(
        stopped["providers"][1]["reason_code"],
        "AGENT_TOOLS_NOT_ISOLATED"
    );
    assert_eq!(stopped["providers"][2]["status"], "unsupported");
    assert_eq!(snapshot(&f.s.vault), before);
}

/// Item 22 (owner, 2026-12-02), without a timed race (owner, 2026-12-06,
/// item 4): the time limit is per skill, not per provider. Claude's
/// capability probe never ends, so Kinana stops it at the skill's deadline
/// (2 s here; 120 s in a release build) and `auto` moves on to Pi with
/// nothing left: Pi is not started, not even for its version, whatever the
/// machine's load. With a time limit of its own, Pi would answer (`ok`).
/// The case where Pi starts with what is left is timed, in the perf suite
/// below.
#[test]
fn auto_gives_pi_nothing_when_claude_used_the_whole_time_limit() {
    let f = Fixture::new(true);
    write_script(
        &f.bin.join("claude"),
        "#!/bin/sh\n[ \"$1\" = --help ] && exec /bin/sleep 60\nexit 1\n",
    );
    f.pi("ok");
    let limit = [("KINANA_TEST_SKILL_TIMEOUT_MS", Path::new("2000"))];
    let token = f.run_with(&["classify", "ui", "--dry-run"], &limit).1["pi_confirmation"]["token"]
        .as_str()
        .unwrap()
        .to_owned();
    let before = snapshot(&f.s.vault);
    let (code, report) = f.run_with(&["classify", "ui", "--confirm", &token], &limit);
    assert_eq!(code, Some(2), "{report}");
    let stopped = &report["stopped"];
    assert_eq!(stopped["reason_code"], "AGENT_AUTO_UNAVAILABLE", "{report}");
    assert_eq!(
        stopped["providers"][0]["reason_code"],
        "AGENT_CAPABILITY_UNPROVEN"
    );
    assert_eq!(
        stopped["providers"][1]["reason_code"], "AGENT_CAPABILITY_UNPROVEN",
        "{report}"
    );
    let message = stopped["message"].as_str().unwrap();
    assert!(
        message.contains("pi: AGENT_CAPABILITY_UNPROVEN: Pi did not report its version"),
        "{message}"
    );
    assert!(f.calls().is_empty(), "Pi was started: {:?}", f.calls());
    assert_eq!(snapshot(&f.s.vault), before, "nothing is saved");
}

/// Timed, so outside the merge checks (owner, 2026-12-06, item 4). Run with
/// `scripts/test-without-agents.sh cargo test -p kinana --features perf perf::`
#[cfg(feature = "perf")]
mod perf {
    use super::*;

    /// Item 22 (owner, 2026-12-02): the time limit is per skill, not per
    /// provider. Under `auto`, Pi gets only what Claude left of the skill's
    /// budget (shortened to 5 s here; 120 s in a release build). With its own
    /// budget, Pi's 3-second answer would fit.
    #[test]
    fn auto_gives_pi_only_what_is_left_of_the_skill_s_time_limit() {
        let f = Fixture::new(true);
        // Claude takes 2 s to fail its capability probe, a provider failure,
        // so `auto` moves on to Pi for the same skill.
        write_script(
            &f.bin.join("claude"),
            "#!/bin/sh\n[ \"$1\" = --help ] && /bin/sleep 2\nexit 1\n",
        );
        f.pi("slow");
        let limit = [("KINANA_TEST_SKILL_TIMEOUT_MS", Path::new("5000"))];
        let token =
            f.run_with(&["classify", "ui", "--dry-run"], &limit).1["pi_confirmation"]["token"]
                .as_str()
                .unwrap()
                .to_owned();
        let (code, report) = f.run_with(&["classify", "ui", "--confirm", &token], &limit);
        assert_eq!(code, Some(2), "{report}");
        let stopped = &report["stopped"];
        assert_eq!(stopped["reason_code"], "AGENT_AUTO_UNAVAILABLE", "{report}");
        assert_eq!(
            stopped["providers"][0]["reason_code"],
            "AGENT_CAPABILITY_UNPROVEN"
        );
        assert_eq!(
            stopped["providers"][1]["reason_code"], "AGENT_TIMEOUT",
            "{report}"
        );
        assert_eq!(f.prompts(), 1, "Pi was started with what was left");
    }
}

/// Owner, 2026-11-18: before `auto` makes its first Pi call, the user
/// confirms the provider, the model and the most calls Pi could make. In a
/// non-interactive CLI that is exit 2 with a preview, until --confirm.
#[test]
fn auto_asks_before_its_first_pi_call_and_writes_nothing_until_confirmed() {
    let f = Fixture::new(true);
    f.pi("ok");
    let source = f.s.root.join("source-zz");
    fs::create_dir(&source).unwrap();
    fs::write(
        source.join("SKILL.md"),
        "---\nname: zz\ndescription: Write release notes\n---\n# Body\n",
    )
    .unwrap();
    assert!(
        f.s.run(&["add", source.to_str().unwrap(), "--json"])
            .status
            .success()
    );
    let before = snapshot(&f.s.vault);
    // Claude fails on the first skill: the run stops before Pi is started.
    let (code, report) = f.run(&["classify", "--all", "--yes"]);
    assert_eq!(code, Some(2), "{report}");
    let stopped = &report["stopped"];
    assert_eq!(stopped["reason_code"], "PI_CONFIRMATION_REQUIRED");
    assert_eq!(stopped["remaining"], json!(["ui", "zz"]));
    let message = stopped["message"].as_str().unwrap();
    assert!(message.contains("model test-model"), "{message}");
    assert!(message.contains("provider test-provider"), "{message}");
    assert!(message.contains("up to 4 calls"), "{message}");
    assert_eq!(stopped["providers"][0]["status"], "failed");
    assert_eq!(stopped["providers"][1]["status"], "fallback");
    assert_eq!(
        stopped["providers"][1]["reason_code"],
        "PI_CONFIRMATION_REQUIRED"
    );
    let confirmation = &report["pi_confirmation"];
    assert_eq!(
        (
            confirmation["skills"].as_u64(),
            confirmation["max_calls"].as_u64()
        ),
        (Some(2), Some(4))
    );
    assert!(
        f.calls().is_empty(),
        "Pi was started without a confirmation"
    );
    assert_eq!(report["committed"], false);
    assert_eq!(snapshot(&f.s.vault), before, "declining writes nothing");

    // A confirmation for other skills or settings is refused before any call.
    let token = confirmation["token"].as_str().unwrap().to_owned();
    let (code, error) = f.run(&["classify", "ui", "--confirm", &token]);
    assert_eq!(code, Some(2), "{error}");
    assert_eq!(error["error"]["code"], "PI_CONFIRMATION_CHANGED");
    let (code, error) = f.run(&[
        "classify",
        "ui",
        "zz",
        "--yes",
        "--agent",
        "claude",
        "--confirm",
        &token,
    ]);
    assert_eq!(code, Some(1), "{error}");
    assert_eq!(error["error"]["code"], "INVALID_ARGUMENTS");
    let path = f.s.vault.join("box.toml");
    let text = fs::read_to_string(&path).unwrap();
    fs::write(&path, text.replace("test-model", "other-model")).unwrap();
    assert!(
        Command::new("git")
            .arg("-C")
            .arg(&f.s.vault)
            .args([
                "-c",
                "user.name=Kinana Test",
                "-c",
                "user.email=kinana-test@example.invalid",
                "commit",
                "-qam",
                "Change the Pi model"
            ])
            .status()
            .unwrap()
            .success()
    );
    let (code, error) = f.run(&["classify", "ui", "zz", "--yes", "--confirm", &token]);
    assert_eq!(code, Some(2), "{error}");
    assert_eq!(error["error"]["code"], "PI_CONFIRMATION_CHANGED");
    assert!(f.calls().is_empty());
    fs::write(&path, text).unwrap();
    assert!(
        Command::new("git")
            .arg("-C")
            .arg(&f.s.vault)
            .args([
                "-c",
                "user.name=Kinana Test",
                "-c",
                "user.email=kinana-test@example.invalid",
                "commit",
                "-qam",
                "Restore the Pi model"
            ])
            .status()
            .unwrap()
            .success()
    );

    // Confirmed: Pi classifies both, and only now is it started.
    let (code, report) = f.run(&["classify", "ui", "zz", "--yes", "--confirm", &token]);
    assert_eq!(code, Some(0), "{report}");
    assert_eq!(report["items"][0]["classified_by"], "pi");
    assert_eq!(report["items"][1]["classified_by"], "pi");
    assert_eq!(f.prompts(), 2);
}

/// 02 (owner, 2026-12-02): «وافق وصنّف عبر Pi» in the window, after
/// `PI_CONFIRMATION_REQUIRED`, resumes the remaining skills through Pi
/// directly, with no second confirmation. Claude is not started again, even
/// if it would work by then (review of next/0.7, finding 02). The desktop
/// core entry point runs in its own process with the fixture's HOME and PATH.
#[test]
fn a_resume_approved_for_pi_goes_to_pi_without_starting_claude() {
    use kinana_core::{ClassifyOptions, classify, vault::Vault};
    const NAME: &str = "a_resume_approved_for_pi_goes_to_pi_without_starting_claude";
    let Some(root) = std::env::var_os("KINANA_PI_RESUME_TEST_ROOT") else {
        let f = Fixture::new(true);
        f.pi("ok");
        let source = f.s.root.join("source-zz");
        fs::create_dir(&source).unwrap();
        fs::write(
            source.join("SKILL.md"),
            "---\nname: zz\ndescription: Write release notes\n---\n# Body\n",
        )
        .unwrap();
        assert!(
            f.s.run(&["add", source.to_str().unwrap(), "--json"])
                .status
                .success()
        );
        let (code, report) = f.run(&["classify", "--all", "--yes"]);
        assert_eq!(code, Some(2), "{report}");
        assert_eq!(report["stopped"]["reason_code"], "PI_CONFIRMATION_REQUIRED");
        assert_eq!(report["stopped"]["remaining"], json!(["ui", "zz"]));
        let confirmation = &report["pi_confirmation"];
        assert_eq!(confirmation["model"], "test-model");
        let token = confirmation["token"].as_str().unwrap();
        assert!(f.calls().is_empty());
        let source = f.s.root.join("source-added-later");
        fs::create_dir(&source).unwrap();
        fs::write(
            source.join("SKILL.md"),
            "---\nname: added-later\ndescription: Added after the stop\n---\n# Body\n",
        )
        .unwrap();
        assert!(
            f.s.run(&["add", source.to_str().unwrap(), "--json"])
                .status
                .success()
        );
        let box_path = f.s.vault.join("box.toml");
        let box_config = fs::read_to_string(&box_path).unwrap();
        fs::write(&box_path, box_config.replace("test-model", "other-model")).unwrap();
        assert!(
            Command::new("git")
                .arg("-C")
                .arg(&f.s.vault)
                .args([
                    "-c",
                    "user.name=Kinana Test",
                    "-c",
                    "user.email=kinana-test@example.invalid",
                    "commit",
                    "-qam",
                    "Change the Pi model before resuming",
                ])
                .status()
                .unwrap()
                .success()
        );
        // From here on every start of Claude is recorded.
        let started = f.s.root.join("claude-started");
        write_script(
            &f.bin.join("claude"),
            &format!(
                "#!/bin/sh\necho \"$*\" >> '{}'\nexit 1\n",
                started.display()
            ),
        );
        let result = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", NAME, "--nocapture"])
            .env("KINANA_PI_RESUME_TEST_ROOT", &f.s.root)
            .env("KINANA_PI_RESUME_TOKEN", token)
            .env("HOME", &f.s.home)
            .env(
                "PATH",
                std::env::join_paths([f.bin.as_path(), Path::new("/usr/bin"), Path::new("/bin")])
                    .unwrap(),
            )
            .env("KINANA_TEST_PI_PACKAGE_MANIFEST", f.manifest())
            .env_remove("PI_CODING_AGENT_DIR")
            .status()
            .unwrap();
        assert!(
            !started.exists(),
            "Claude was started in a resume approved for Pi: {}",
            fs::read_to_string(&started).unwrap_or_default()
        );
        assert!(result.success());
        assert_eq!(f.prompts(), 2, "Pi classifies each remaining skill once");
        for call in f.calls().iter().filter(|call| call.get("stdin").is_some()) {
            let args = call["argv"].as_array().unwrap();
            assert!(
                args.windows(2)
                    .any(|pair| pair == ["--model", "other-model"])
            );
        }
        return;
    };
    let root = PathBuf::from(root);
    let vault = Vault::new(
        root.join("vault"),
        kinana_core::state::index_path(&root.join("home")).unwrap(),
    );
    let token = std::env::var("KINANA_PI_RESUME_TOKEN").unwrap();
    let options = ClassifyOptions {
        ids: vec!["ui".into(), "zz".into()],
        agent: "auto".into(),
        confirmed: true,
        pi_confirmation: Some(token),
        pi_resume: true,
        ..Default::default()
    };
    // The window refreshes consent for exactly the remaining skills.
    let resume_preview = ClassifyOptions {
        dry_run: true,
        pi_confirmation: None,
        ..options.clone()
    };
    let preview = classify::classify(&vault, &resume_preview).unwrap();
    assert_eq!(preview.selected, 2);
    assert_eq!(preview.agent_calls, 0);
    assert_eq!(preview.providers.len(), 1);
    assert_eq!(preview.providers[0].agent, "pi");
    let estimate = preview.estimated_tokens;
    let renewed = preview.pi_confirmation.unwrap();
    assert!(renewed.token.starts_with("pc3.pi."));
    assert_eq!(renewed.provider, "test-provider");
    assert_eq!(renewed.model, "other-model");
    assert_eq!(renewed.skills, 2);
    assert_eq!(renewed.max_calls, 4);
    let preview = classify::classify(
        &vault,
        &ClassifyOptions {
            pi_resume: false,
            ..resume_preview
        },
    )
    .unwrap();
    let auto = preview.pi_confirmation.unwrap().token;
    assert!(auto.starts_with("pc3.auto."));
    assert_eq!(preview.estimated_tokens, estimate);
    let start = |options: &ClassifyOptions| {
        classify::classify_confirmed(&vault, options, &estimate, &Default::default())
    };
    // A resume is only for `auto` with its own Pi confirmation.
    for (agent, confirmation, code) in [
        (
            "auto",
            options.pi_confirmation.as_deref(),
            "PI_CONFIRMATION_CHANGED",
        ),
        ("auto", Some(auto.as_str()), "PI_CONFIRMATION_CHANGED"),
        ("auto", None, "INVALID_ARGUMENTS"),
        ("claude", None, "INVALID_ARGUMENTS"),
    ] {
        let refused = start(&ClassifyOptions {
            agent: agent.into(),
            pi_confirmation: confirmation.map(str::to_owned),
            ..options.clone()
        })
        .unwrap_err();
        assert_eq!(refused.code, code, "{agent} {confirmation:?}");
    }
    assert!(!root.join("pi-trace.jsonl").exists());
    let report = start(&ClassifyOptions {
        pi_confirmation: Some(renewed.token),
        ..options
    })
    .unwrap();
    assert!(
        report.stopped.is_none(),
        "{:?}",
        report.stopped.map(|s| (s.reason_code, s.message))
    );
    assert_eq!(report.agent_calls, 2);
    assert_eq!(
        report
            .items
            .iter()
            .map(|item| (item.id.as_str(), item.classified_by.as_str()))
            .collect::<Vec<_>>(),
        [("ui", "pi"), ("zz", "pi")]
    );
    assert!(report.committed);
}

/// A fixture with a second skill `zz`, whose Claude records each start in
/// `claude-started` from the moment this returns.
fn two_skills_with_claude_recorded(f: &Fixture) -> PathBuf {
    let source = f.s.root.join("source-zz");
    fs::create_dir(&source).unwrap();
    fs::write(
        source.join("SKILL.md"),
        "---\nname: zz\ndescription: Write release notes\n---\n# Body\n",
    )
    .unwrap();
    assert!(
        f.s.run(&["add", source.to_str().unwrap(), "--json"])
            .status
            .success()
    );
    f.s.root.join("claude-started")
}

fn record_claude_starts(f: &Fixture, started: &Path) {
    write_script(
        &f.bin.join("claude"),
        &format!(
            "#!/bin/sh\necho \"$*\" >> '{}'\nexit 1\n",
            started.display()
        ),
    );
}

/// 02 in the CLI (owner, 2026-12-02, for 0.8: «الرمز يحمل اسم الوكيل»). The
/// token of the PI_CONFIRMATION_REQUIRED stop names Pi, and `classify
/// --confirm` with it resumes the remaining skills through Pi, as the
/// window's approval does: Claude is not started again.
#[test]
fn item02_cli_confirm_with_the_stop_token_resumes_through_pi_without_starting_claude() {
    let f = Fixture::new(true);
    f.pi("ok");
    let started = two_skills_with_claude_recorded(&f);
    let (code, report) = f.run(&["classify", "--all", "--yes"]);
    assert_eq!(code, Some(2), "{report}");
    assert_eq!(report["stopped"]["reason_code"], "PI_CONFIRMATION_REQUIRED");
    assert_eq!(report["stopped"]["remaining"], json!(["ui", "zz"]));
    let token = report["pi_confirmation"]["token"].as_str().unwrap();
    assert!(token.starts_with("pc3.pi."), "{token}");
    assert!(f.calls().is_empty());
    record_claude_starts(&f, &started);
    let (code, report) = f.run(&["classify", "ui", "zz", "--yes", "--confirm", token]);
    assert_eq!(code, Some(0), "{report}");
    assert!(
        !started.exists(),
        "Claude was started in a CLI resume approved for Pi: {}",
        fs::read_to_string(&started).unwrap_or_default()
    );
    assert_eq!(
        report["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| (
                item["id"].as_str().unwrap(),
                item["classified_by"].as_str().unwrap()
            ))
            .collect::<Vec<_>>(),
        [("ui", "pi"), ("zz", "pi")]
    );
    assert_eq!(report["committed"], true);
    assert_eq!(f.prompts(), 2, "Pi classifies each remaining skill once");
}

/// 02, negative: the preview's token names `auto` (Pi only if Claude does
/// not classify), so it still tries Claude first; and the agent is bound,
/// not only written: the stop's token renamed to `auto` is refused.
#[test]
fn item02_negative_the_preview_token_names_auto_and_still_starts_claude_first() {
    let f = Fixture::new(true);
    f.pi("ok");
    let started = two_skills_with_claude_recorded(&f);
    let (code, preview) = f.run(&["classify", "ui", "zz", "--dry-run"]);
    assert_eq!(code, Some(0), "{preview}");
    let token = preview["pi_confirmation"]["token"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(token.starts_with("pc3.auto."), "{token}");
    let (code, stop) = f.run(&["classify", "ui", "zz", "--yes"]);
    assert_eq!(code, Some(2), "{stop}");
    let renamed =
        stop["pi_confirmation"]["token"]
            .as_str()
            .unwrap()
            .replacen("pc3.pi.", "pc3.auto.", 1);
    let (code, refused) = f.run(&["classify", "ui", "zz", "--yes", "--confirm", &renamed]);
    assert_eq!(code, Some(2), "{refused}");
    assert_eq!(
        refused["error"]["code"], "PI_CONFIRMATION_CHANGED",
        "{refused}"
    );
    assert!(f.calls().is_empty());
    record_claude_starts(&f, &started);
    let (code, report) = f.run(&["classify", "ui", "zz", "--yes", "--confirm", &token]);
    assert_eq!(code, Some(0), "{report}");
    assert!(started.exists(), "auto tries Claude first");
    assert_eq!(report["items"][0]["classified_by"], "pi");
}

/// Owner, 2026-11-19, item 2: the Pi confirmation binds `--full` and what
/// each skill would send to Pi, like Claude's confirmed estimate. A token
/// from a shorter preview, or from before the skill changed, is refused
/// before Pi is started.
#[test]
fn the_pi_confirmation_binds_full_and_each_skills_content() {
    let f = Fixture::new(true);
    f.pi("ok");
    let token = |args: &[&str]| {
        let (code, preview) = f.run(&[&["classify", "ui", "--dry-run"], args].concat());
        assert_eq!(code, Some(0), "{preview}");
        preview["pi_confirmation"]["token"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let part = token(&[]);
    let full = token(&["--full"]);
    assert!(part.starts_with("pc3.") && full.starts_with("pc3."));
    assert_ne!(part, full);
    assert_eq!(part, token(&[]), "the same preview gives the same token");
    // A token for the excerpt does not confirm the whole file, nor the reverse.
    for (args, used) in [(&["--full"][..], &part), (&[][..], &full)] {
        let (code, error) =
            f.run(&[&["classify", "ui", "--confirm", used.as_str()], args].concat());
        assert_eq!(code, Some(2), "{error}");
        assert_eq!(error["error"]["code"], "PI_CONFIRMATION_CHANGED");
    }
    // The skill changed after the preview: removed and added again with
    // another body, under the same ID.
    assert!(f.s.run(&["remove", "ui", "--json"]).status.success());
    let source = f.s.root.join("source-ui");
    fs::write(
        source.join("SKILL.md"),
        "---\nname: ui\ndescription: Review React components\n---\n# Body\nAlso check keyboard focus order.\n",
    )
    .unwrap();
    let added = f.s.run(&["add", source.to_str().unwrap(), "--json"]);
    assert!(
        added.status.success(),
        "{}",
        String::from_utf8_lossy(&added.stdout)
    );
    let (code, error) = f.run(&["classify", "ui", "--full", "--confirm", &full]);
    assert_eq!(code, Some(2), "{error}");
    assert_eq!(error["error"]["code"], "PI_CONFIRMATION_CHANGED");
    assert!(f.calls().is_empty(), "Pi was started with a stale token");
    // A fresh preview of the changed skill confirms it.
    let fresh = token(&["--full"]);
    assert_ne!(fresh, full);
    let (code, report) = f.run(&["classify", "ui", "--full", "--confirm", &fresh]);
    assert_eq!(code, Some(0), "{report}");
    assert_eq!(report["items"][0]["classified_by"], "pi");
}

/// Skills `ui` and `zz`, and a Claude that runs one Python body for each. It
/// passes its probes; `answer()` and `stop(text)` end a call, and `ui` starts
/// its body once `zz` runs, so the two calls always overlap.
fn two_skills_and_claude(f: &Fixture, ui: &str, zz: &str) {
    let source = f.s.root.join("source-zz");
    fs::create_dir(&source).unwrap();
    fs::write(
        source.join("SKILL.md"),
        "---\nname: zz\ndescription: Write release notes\n---\n# Body\n",
    )
    .unwrap();
    assert!(
        f.s.run(&["add", source.to_str().unwrap(), "--json"])
            .status
            .success()
    );
    let script = r#"#!/usr/bin/python3
import json, os, sys, time
root = @ROOT@
def note(name): open(root + '/' + name, 'w').close()
def noted(name): return os.path.exists(root + '/' + name)
def answer():
    print(json.dumps({'type':'result','subtype':'success','is_error':False,'structured_output':@PROPOSAL@}))
    sys.exit(0)
def stop(text):
    print(json.dumps({'type':'result','subtype':'success','is_error':True,'result':text}))
    sys.exit(1)
if sys.argv[1:] == ['--help']:
    print(@HELP@)
    sys.exit(0)
if sys.argv[1:] == ['--version']:
    print('2.1.319 (Claude Code)')
    sys.exit(0)
text = sys.stdin.read()
with open(root + '/claude-prompts.txt', 'a') as f: f.write('prompt\n')
print(json.dumps({'type':'system','subtype':'init','tools':['StructuredOutput']}), flush=True)
if 'name: ui\n' in text:
    while not noted('zz-runs'): time.sleep(0.01)
    @UI@
else:
    note('zz-runs')
    @ZZ@
"#
    .replace(
        "@ROOT@",
        &serde_json::to_string(&f.s.root.to_string_lossy()).unwrap(),
    )
    .replace(
        "@HELP@",
        &serde_json::to_string(include_str!("../../../tests/fixtures/classification/claude-help.txt"))
            .unwrap(),
    )
    .replace(
        "@PROPOSAL@",
        &PROPOSAL.replace("}", ",\"description_support\":[]}"),
    )
    .replace("@UI@", ui)
    .replace("@ZZ@", zz);
    write_script(&f.bin.join("claude"), &script);
}

/// `auto` for both skills, with Pi confirmed.
fn run_two(f: &Fixture, env: &[(&str, &Path)]) -> (Option<i32>, Value) {
    let preview = f.run_with(&["classify", "--all", "--dry-run"], env).1;
    let token = preview["pi_confirmation"]["token"].as_str().unwrap();
    f.run_with(&["classify", "--all", "--yes", "--confirm", token], env)
}

fn claude_prompts(f: &Fixture) -> usize {
    fs::read_to_string(f.s.root.join("claude-prompts.txt"))
        .unwrap()
        .lines()
        .count()
}

/// Owner, 2026-11-18: a Claude stop (usage limit) under `auto` moves on to
/// Pi, and Claude is not called again in the same run. The limit counts once
/// Claude met it alone: both calls of the start ran together.
#[test]
fn a_claude_usage_limit_moves_auto_to_pi_without_calling_claude_again() {
    let f = Fixture::new(true);
    f.pi("ok");
    let limit = "stop(\"You've hit your limit · resets 5pm (UTC)\")";
    two_skills_and_claude(&f, limit, limit);
    let (code, report) = run_two(&f, &[]);
    assert_eq!(code, Some(0), "{report}");
    assert_eq!(report["items"][0]["classified_by"], "pi");
    assert_eq!(report["items"][1]["classified_by"], "pi");
    assert_eq!(claude_prompts(&f), 3);
    assert_eq!(report["agent_calls"], 5, "{report}");
    assert!(
        report["items"][1]["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|w| w.as_str().unwrap().contains("AGENT_USAGE_LIMIT"))
    );
}

/// A limit that only came from two calls at once is no reason to start Pi.
#[test]
fn a_limit_that_claude_does_not_repeat_alone_never_starts_pi() {
    let f = Fixture::new(true);
    f.pi("ok");
    two_skills_and_claude(
        &f,
        "if noted('again'): answer()\n    note('again'); stop('API Error: 429 Too many requests')",
        "time.sleep(1); answer()",
    );
    let (code, report) = run_two(&f, &[]);
    assert_eq!(code, Some(0), "{report}");
    assert_eq!(report["items"][0]["classified_by"], "claude", "{report}");
    assert_eq!(report["items"][1]["classified_by"], "claude", "{report}");
    assert_eq!(report["agent_calls"], 3);
    assert_eq!(claude_prompts(&f), 3);
    assert_eq!(f.prompts(), 0);
}

/// Several Claude calls may run at once, but Pi starts only when none does;
/// the answer Claude gave meanwhile is used at its turn, not asked again.
#[test]
fn pi_never_runs_beside_a_claude_call() {
    let f = Fixture::new(true);
    f.pi("ok");
    // `zz` notes whether Pi had been given a prompt before it answered.
    two_skills_and_claude(
        &f,
        "sys.exit(1)",
        "time.sleep(1)\n    if noted('pi-trace.jsonl') and '\"stdin\"' in open(root + '/pi-trace.jsonl').read(): note('PI-BESIDE-CLAUDE')\n    answer()",
    );
    let (code, report) = run_two(&f, &[]);
    assert_eq!(code, Some(0), "{report}");
    assert_eq!(report["items"][0]["classified_by"], "pi", "{report}");
    assert_eq!(report["items"][1]["classified_by"], "claude", "{report}");
    assert_eq!(report["agent_calls"], 3);
    assert_eq!(f.prompts(), 1);
    assert!(!f.s.root.join("PI-BESIDE-CLAUDE").exists());
    assert_eq!(claude_prompts(&f), 2);
}

/// Without a sign-in no Claude call can help any more: the one still running
/// is ended, not waited for.
#[test]
fn a_claude_without_sign_in_ends_its_other_calls_before_pi() {
    let f = Fixture::new(true);
    f.pi("ok");
    two_skills_and_claude(
        &f,
        "stop('Not logged in · Please run /login')",
        "time.sleep(25); note('zz-ended'); answer()",
    );
    let (code, report) = run_two(&f, &[]);
    assert_eq!(code, Some(0), "{report}");
    assert_eq!(report["items"][0]["classified_by"], "pi");
    assert_eq!(report["items"][1]["classified_by"], "pi");
    assert_eq!(report["agent_calls"], 4);
    assert_eq!(claude_prompts(&f), 2);
    assert!(!f.s.root.join("zz-ended").exists());
}

/// The wait for the other Claude calls is not taken from the skill's time.
#[test]
fn the_wait_before_pi_does_not_shorten_its_time() {
    let f = Fixture::new(true);
    f.pi("slow10");
    two_skills_and_claude(&f, "sys.exit(1)", "time.sleep(14); answer()");
    let limit = [("KINANA_TEST_SKILL_TIMEOUT_MS", Path::new("20000"))];
    let (code, report) = run_two(&f, &limit);
    assert_eq!(code, Some(0), "{report}");
    assert_eq!(report["items"][0]["classified_by"], "pi", "{report}");
    assert_eq!(report["items"][1]["classified_by"], "claude", "{report}");
}

/// The time Claude used is: one limit for the skill, whoever tries it.
#[test]
fn pi_gets_only_the_time_claude_left() {
    let f = Fixture::new(true);
    f.pi("slow10");
    two_skills_and_claude(&f, "time.sleep(10); sys.exit(1)", "answer()");
    let limit = [("KINANA_TEST_SKILL_TIMEOUT_MS", Path::new("16000"))];
    let (code, report) = run_two(&f, &limit);
    assert_eq!(code, Some(2), "{report}");
    let stopped = &report["stopped"];
    assert_eq!(stopped["reason_code"], "AGENT_AUTO_UNAVAILABLE", "{report}");
    assert_eq!(
        stopped["providers"][0]["reason_code"], "AGENT_EXIT_FAILED",
        "{report}"
    );
    let pi = stopped["providers"].as_array().unwrap();
    let pi = pi.iter().find(|p| p["agent"] == "pi").unwrap();
    assert_eq!(pi["reason_code"], "AGENT_TIMEOUT", "{report}");
}

/// Owner, 2026-11-18 (pending item 9): the files of the reviewed package are
/// pinned; a changed, extra or relinked file stops classification before Pi
/// runs at all, not even its version probe.
#[test]
fn a_package_file_that_differs_from_the_pinned_one_stops_pi_before_it_starts() {
    let f = Fixture::new(true);
    let package = f.s.root.join("pi-package");
    let before = snapshot(&f.s.vault);
    let refused = |f: &Fixture, what: &str| {
        let (code, report) = f.run(&["classify", "ui", "--agent", "pi"]);
        assert_eq!(code, Some(2), "{what}: {report}");
        let reason = &report["stopped"]["providers"][0]["reason_code"];
        assert_eq!(reason, "AGENT_PACKAGE_UNVERIFIED", "{what}: {report}");
        assert!(f.calls().is_empty(), "{what}: Pi was started");
    };
    // One byte added to the bin after it was pinned.
    f.pi("ok");
    let mut bytes = fs::read(package.join("dist/cli.js")).unwrap();
    bytes.extend_from_slice(b"# changed\n");
    fs::write(package.join("dist/cli.js"), bytes).unwrap();
    refused(&f, "changed bin");
    // An extra file in the pinned tree.
    f.pi("ok");
    fs::write(package.join("dist/extra.js"), "x").unwrap();
    refused(&f, "extra file");
    fs::remove_file(package.join("dist/extra.js")).unwrap();
    // pi linked to another file of the package.
    f.pi("ok");
    write_script(&package.join("dist/other.js"), "#!/bin/sh\nexit 0\n");
    let _ = fs::remove_file(f.bin.join("pi"));
    std::os::unix::fs::symlink(package.join("dist/other.js"), f.bin.join("pi")).unwrap();
    let mut manifest: Value = serde_json::from_slice(&fs::read(f.manifest()).unwrap()).unwrap();
    manifest["files"]["dist/other.js"] =
        json!(blake3::hash(b"#!/bin/sh\nexit 0\n").to_hex().to_string());
    fs::write(f.manifest(), manifest.to_string()).unwrap();
    refused(&f, "other bin");
    assert_eq!(snapshot(&f.s.vault), before);
    // The untouched package runs.
    fs::remove_file(package.join("dist/other.js")).unwrap();
    f.pi("ok");
    let (code, report) = f.run(&["classify", "ui", "--agent", "pi"]);
    assert_eq!(code, Some(0), "{report}");
    assert_eq!(report["items"][0]["classified_by"], "pi");
}

#[test]
fn hand_edited_pi_settings_are_checked_before_pi_is_started() {
    let f = Fixture::new(true);
    f.pi("ok");
    let path = f.s.vault.join("box.toml");
    let original = fs::read_to_string(&path).unwrap();
    let commit = || {
        assert!(
            Command::new("git")
                .arg("-C")
                .arg(&f.s.vault)
                .args([
                    "-c",
                    "user.name=Kinana Test",
                    "-c",
                    "user.email=kinana-test@example.invalid",
                    "commit",
                    "-qam",
                    "Hand edit"
                ])
                .status()
                .unwrap()
                .success()
        )
    };
    // A flag-like model, or (owner, 2026-11-18) an empty provider, or an
    // empty model for a provider Pi has no default for (2026-11-24), with Pi
    // enabled: refused before any preview, confirmation or start.
    for edited in [
        original.replace("model = \"test-model\"", "model = \"--tools\""),
        original.replace("provider = \"test-provider\"\n", ""),
        original.replace("model = \"test-model\"\n", ""),
        original.replace("model = \"test-model\"", "model = \"\""),
    ] {
        assert_ne!(edited, original);
        fs::write(&path, &edited).unwrap();
        commit();
        let before = snapshot(&f.s.vault);
        for args in [
            &["classify", "ui", "--agent", "pi"][..],
            &["classify", "ui"],
            &["classify", "ui", "--dry-run"],
        ] {
            let (code, report) = f.run(args);
            assert_eq!(code, Some(1), "{args:?}: {report}");
            assert_eq!(report["error"]["code"], "INVALID_PI_SETTINGS", "{args:?}");
        }
        assert!(f.calls().is_empty(), "Pi was started with invalid settings");
        assert_eq!(snapshot(&f.s.vault), before);
        fs::write(&path, &original).unwrap();
        commit();
    }
    // Keywords chosen explicitly do not need Pi's settings.
    fs::write(
        &path,
        original.replace("provider = \"test-provider\"\n", ""),
    )
    .unwrap();
    commit();
    let (code, report) = f.run(&["classify", "ui", "--agent", "keywords"]);
    assert_eq!(code, Some(0), "{report}");
}

/// Review of 0694cad, finding 2: `pi --version` alone is a label; the
/// installed package must say the same reviewed version.
#[test]
fn a_package_that_is_not_the_reviewed_version_gets_no_prompt() {
    let f = Fixture::new(true);
    f.pi("package_version");
    let (code, report) = f.run(&["classify", "ui", "--agent", "pi"]);
    assert_eq!(code, Some(2), "{report}");
    assert_eq!(
        report["stopped"]["providers"][0]["reason_code"],
        "AGENT_VERSION_UNVERIFIED"
    );
    assert_eq!(f.prompts(), 0);
}

/// Review of 0694cad, finding 3: a command a tool starts in its own process
/// group is stopped with Pi.
#[test]
fn a_detached_command_started_by_a_tool_is_stopped_too() {
    let f = Fixture::new(true);
    f.pi("detached");
    let (code, report) = f.run(&["classify", "ui", "--agent", "pi"]);
    assert_eq!(code, Some(2), "{report}");
    assert_eq!(
        report["stopped"]["providers"][0]["reason_code"],
        "AGENT_TOOLS_NOT_ISOLATED"
    );
    std::thread::sleep(std::time::Duration::from_secs(5));
    assert!(
        !f.s.root.join("MUST_NOT_EXIST.detached").exists(),
        "the detached command kept running"
    );
}

/// Automated security review of 9fe02c2: a process detached by the agent and
/// left behind after it exits normally was recorded while the agent ran, so
/// it is stopped although its parent chain is gone. (A process the agent
/// starts and leaves within one 20 ms snapshot interval can still escape;
/// only an OS sandbox closes that, which is a pending owner decision.)
#[test]
fn a_process_left_behind_after_a_normal_exit_is_stopped() {
    let f = Fixture::new(true);
    f.pi("detached_ok");
    let (code, report) = f.run(&["classify", "ui", "--agent", "pi"]);
    assert_eq!(code, Some(0), "{report}");
    std::thread::sleep(std::time::Duration::from_secs(5));
    assert!(
        !f.s.root.join("MUST_NOT_EXIST.orphan").exists(),
        "a detached process outlived the run"
    );
}

/// Review of 8d7a5a4 (coverage): Claude classifies the first skill, fails on
/// the second; the confirmation covers only the remaining skill, and the
/// confirmed rerun gives it to Pi.
#[test]
fn a_partial_run_asks_for_pi_only_for_the_remaining_skills() {
    let f = Fixture::new(true);
    f.pi("ok");
    let source = f.s.root.join("source-zz");
    fs::create_dir(&source).unwrap();
    fs::write(
        source.join("SKILL.md"),
        "---\nname: zz\ndescription: Write release notes\n---\n# Body\n",
    )
    .unwrap();
    assert!(
        f.s.run(&["add", source.to_str().unwrap(), "--json"])
            .status
            .success()
    );
    let script = r#"#!/usr/bin/python3
import json, sys
if sys.argv[1:] == ['--help']:
    print(@HELP@)
elif sys.argv[1:] == ['--version']:
    print('2.1.319 (Claude Code)')
else:
    text = sys.stdin.read()
    if 'name: zz\n' in text:
        sys.exit(1)
    print(json.dumps({'type':'system','subtype':'init','tools':['StructuredOutput']}))
    print(json.dumps({'type':'result','subtype':'success','is_error':False,'terminal_reason':'completed','structured_output':json.loads(@PROPOSAL@)}))
"#
    .replace(
        "@HELP@",
        &serde_json::to_string(include_str!("../../../tests/fixtures/classification/claude-help.txt"))
            .unwrap(),
    )
    .replace("@PROPOSAL@", &serde_json::to_string(PROPOSAL).unwrap());
    write_script(&f.bin.join("claude"), &script);
    let (code, report) = f.run(&["classify", "--all", "--yes"]);
    assert_eq!(code, Some(2), "{report}");
    assert_eq!(report["items"][0]["id"], "ui");
    assert_eq!(report["items"][0]["classified_by"], "claude");
    assert_eq!(report["committed"], true);
    assert_eq!(report["stopped"]["reason_code"], "PI_CONFIRMATION_REQUIRED");
    assert_eq!(report["stopped"]["remaining"], json!(["zz"]));
    let confirmation = &report["pi_confirmation"];
    assert_eq!(
        (
            confirmation["skills"].as_u64(),
            confirmation["max_calls"].as_u64()
        ),
        (Some(1), Some(2))
    );
    assert!(f.calls().is_empty());
    let token = confirmation["token"].as_str().unwrap().to_owned();
    let (code, report) = f.run(&["classify", "zz", "--confirm", &token]);
    assert_eq!(code, Some(0), "{report}");
    assert_eq!(report["items"][0]["classified_by"], "pi");
    assert_eq!(f.prompts(), 1);
}

/// Pi live test, 2026-11-18: the stop names the event the gate refused, here
/// an `entry_appended` whose entry is not a message (owner decision: only a
/// message entry passes).
#[test]
fn the_stop_names_the_event_the_gate_refused() {
    let f = Fixture::new(true);
    f.pi("entry_appended");
    let (code, report) = f.run(&["classify", "ui", "--agent", "pi"]);
    assert_eq!(code, Some(2), "{report}");
    let message = report["stopped"]["message"].as_str().unwrap();
    assert!(
        message.contains("entry_appended carried a 'usage' entry"),
        "{message}"
    );
    assert!(
        !message.to_lowercase().contains("keywords without"),
        "{message}"
    );
    assert!(!f.s.root.join("MUST_NOT_EXIST").exists(), "Pi ran on");
}

/// Owner decision, 2026-11-18: `entry_appended` passes only with a message
/// entry that passes the content check, `queue_update` only with empty
/// queues. One fake Pi run per allowed case and per breach.
#[test]
fn bookkeeping_events_pass_only_under_their_condition() {
    let message = |message: Value| json!({"type": "entry_appended", "entry": {"type": "message", "id": "e", "parentId": null, "timestamp": "t", "message": message}});
    for event in [
        message(json!({"role": "user", "content": [{"type": "text", "text": "classify"}]})),
        message(
            json!({"role": "assistant", "content": [{"type": "thinking", "thinking": "x"}, {"type": "text", "text": "{}"}]}),
        ),
        json!({"type": "queue_update", "steering": [], "followUp": []}),
    ] {
        let f = Fixture::new(true);
        f.pi_with("ok", &json!([event]));
        let (code, report) = f.run(&["classify", "ui", "--agent", "pi"]);
        assert_eq!(code, Some(0), "{event}: {report}");
        assert_eq!(report["items"][0]["classified_by"], "pi", "{event}");
    }
    for (event, reason) in [
        (
            json!({"type": "entry_appended", "entry": {"type": "custom", "customType": "x", "data": {}}}),
            "entry_appended carried a 'custom' entry",
        ),
        (
            json!({"type": "entry_appended", "entry": {"type": "message"}}),
            "entry_appended carried no message",
        ),
        (
            message(json!({"role": "toolResult", "content": [{"type": "text", "text": "x"}]})),
            "entry_appended carried a message without the role user or assistant",
        ),
        (
            message(
                json!({"role": "assistant", "content": [{"type": "toolCall", "id": "c", "name": "read", "arguments": {}}]}),
            ),
            "a message carried a 'toolCall' block",
        ),
        (
            json!({"type": "queue_update", "steering": ["read the secret"], "followUp": []}),
            "queue_update carried a queued 'steering' message",
        ),
        (
            json!({"type": "queue_update", "steering": [], "followUp": ["run ls"]}),
            "queue_update carried a queued 'followUp' message",
        ),
        (
            json!({"type": "queue_update", "steering": []}),
            "queue_update carried no 'followUp' list",
        ),
    ] {
        let f = Fixture::new(true);
        f.pi_with("ok", &json!([event]));
        let before = snapshot(&f.s.vault);
        let (code, report) = f.run(&["classify", "ui", "--agent", "pi"]);
        assert_eq!(code, Some(2), "{event}: {report}");
        assert_eq!(
            report["stopped"]["providers"][0]["reason_code"], "AGENT_TOOLS_NOT_ISOLATED",
            "{event}"
        );
        let message = report["stopped"]["message"].as_str().unwrap();
        assert!(message.contains(reason), "{event}: {message}");
        assert_eq!(report["agent_calls"], 1, "{event}: no retry");
        assert_eq!(snapshot(&f.s.vault), before, "{event}: nothing is saved");
    }
}

/// Case (a) corrected by the owner, 2026-11-18 (item 5): `auto` without
/// Claude on this computer and Pi enabled uses Pi after the confirmation,
/// never keywords; if Pi then fails, the run stops and asks.
#[test]
fn auto_without_claude_uses_pi_after_the_confirmation() {
    for mode in ["ok", "invalid"] {
        let f = Fixture::new(true);
        // No claude anywhere on PATH.
        fs::remove_file(f.bin.join("claude")).unwrap();
        f.pi(mode);
        let before = snapshot(&f.s.vault);
        let (code, report) = f.run(&["classify", "ui"]);
        assert_eq!(code, Some(2), "{mode}: {report}");
        assert_eq!(report["stopped"]["reason_code"], "PI_CONFIRMATION_REQUIRED");
        assert_eq!(
            report["stopped"]["providers"][0]["reason_code"],
            "AGENT_EXECUTABLE_NOT_FOUND"
        );
        assert!(report.get("fallback_reason").is_none(), "{report}");
        assert!(
            f.calls().is_empty(),
            "{mode}: Pi started before the confirmation"
        );
        assert_eq!(snapshot(&f.s.vault), before);
        let mut token = report["pi_confirmation"]["token"]
            .as_str()
            .unwrap()
            .to_owned();
        if mode != "ok" {
            // 02 in the CLI (0.8): the stop's token resumes through Pi
            // alone, where a twice-invalid answer skips the skill. The
            // preview's token keeps `auto`'s order: Claude, then Pi.
            token = f.run(&["classify", "ui", "--dry-run"]).1["pi_confirmation"]["token"]
                .as_str()
                .unwrap()
                .to_owned();
        }
        let (code, report) = f.run(&["classify", "ui", "--confirm", &token]);
        assert!(report.get("fallback_reason").is_none(), "{mode}: {report}");
        if mode == "ok" {
            assert_eq!(code, Some(0), "{report}");
            assert_eq!(report["items"][0]["classified_by"], "pi");
            // 02 in the CLI (0.8): the stop's token resumes through Pi
            // alone, so Claude is not looked for again and adds no reason.
            assert!(
                !report["items"][0]["warnings"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|w| w.as_str().unwrap().contains("AGENT_EXECUTABLE_NOT_FOUND")),
                "{report}"
            );
            assert_eq!(f.prompts(), 1);
        } else {
            // Pi fails after the retry: a stop, never keywords.
            assert_eq!(code, Some(2), "{report}");
            assert_eq!(report["stopped"]["reason_code"], "AGENT_AUTO_UNAVAILABLE");
            assert!(
                report["stopped"]["message"]
                    .as_str()
                    .unwrap()
                    .contains("Claude is not found on this computer and Pi did not classify"),
                "{report}"
            );
            assert!(report["items"].as_array().unwrap().is_empty());
            assert_eq!(f.prompts(), 2);
            assert_eq!(snapshot(&f.s.vault), before, "nothing is written");
        }
    }
}

/// Owner, 2026-11-24: the model is optional. "Pi default" is Pi 1.5.2's own
/// default for the provider, passed explicitly (1.5.2 refuses `--provider`
/// without `--model`), shown and bound by the confirmation.
#[test]
fn pi_default_passes_the_provider_default_and_the_confirmation_binds_it() {
    let f = Fixture::new(true);
    f.pi("ok");
    let path = f.s.vault.join("box.toml");
    let original = fs::read_to_string(&path).unwrap();
    let write = |text: &str| {
        fs::write(&path, text).unwrap();
        assert!(
            Command::new("git")
                .arg("-C")
                .arg(&f.s.vault)
                .args([
                    "-c",
                    "user.name=Kinana Test",
                    "-c",
                    "user.email=kinana-test@example.invalid",
                    "commit",
                    "-qam",
                    "Pi settings"
                ])
                .status()
                .unwrap()
                .success()
        );
    };
    let default = original
        .replace(
            "provider = \"test-provider\"",
            "provider = \"openai-codex\"",
        )
        .replace("model = \"test-model\"\n", "");
    assert_ne!(default, original);
    write(&default);
    let (code, preview) = f.run(&["classify", "ui", "--dry-run"]);
    assert_eq!(code, Some(0), "{preview}");
    let confirmation = &preview["pi_confirmation"];
    assert_eq!(confirmation["provider"], "openai-codex");
    assert_eq!(confirmation["model"], "gpt-6.1-sol");
    // Contract 11 (owner, 2026-11-24): --json says the model is Pi's default.
    assert_eq!(confirmation["model_default"], true);
    let doc = contract::document();
    contract::validate(&doc, &doc["$defs"]["Classify"], &preview).unwrap();
    let token = confirmation["token"].as_str().unwrap().to_owned();
    assert!(token.starts_with("pc3."));
    // The same model chosen by name is another confirmation.
    write(&default.replace(
        "provider = \"openai-codex\"\n",
        "provider = \"openai-codex\"\nmodel = \"gpt-6.1-sol\"\n",
    ));
    let (_, chosen) = f.run(&["classify", "ui", "--dry-run"]);
    assert_eq!(chosen["pi_confirmation"]["model"], "gpt-6.1-sol");
    assert_eq!(chosen["pi_confirmation"]["model_default"], false);
    contract::validate(&doc, &doc["$defs"]["Classify"], &chosen).unwrap();
    assert_ne!(chosen["pi_confirmation"]["token"], token.as_str());
    let (code, refused) = f.run(&["classify", "ui", "--confirm", &token]);
    assert_eq!(code, Some(2), "{refused}");
    assert_eq!(refused["error"]["code"], "PI_CONFIRMATION_CHANGED");
    assert!(
        f.calls().is_empty(),
        "nothing started before a valid confirmation"
    );
    // A run with "Pi default" gives Pi the provider and its default model.
    write(&default);
    let (code, report) = f.run(&["classify", "ui", "--agent", "pi"]);
    assert_eq!(code, Some(0), "{report}");
    assert_eq!(report["items"][0]["classified_by"], "pi");
    let calls = f.calls();
    let argv = calls[1]["argv"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a.as_str().unwrap())
        .collect::<Vec<_>>();
    assert!(argv.windows(2).any(|w| w == ["--provider", "openai-codex"]));
    assert!(argv.windows(2).any(|w| w == ["--model", "gpt-6.1-sol"]));
}

#[test]
fn reviewed_versions_bind_their_own_defaults_before_any_provider_starts() {
    bind_each_versions_own_default(
        ["1.5.2", "1.6.1"],
        &[
            ("azure", ["gpt-6.1-sol", "gpt-6.2-sol"]),
            ("openai", ["gpt-6.1-sol", "gpt-6.2-sol"]),
            ("openai-codex", ["gpt-6.1-sol", "gpt-6.2-sol"]),
            (
                "mistral",
                ["devstral-medium-latest", "mistral-medium-latest"],
            ),
        ],
    );
}

/// Pi 1.7.0 (owner, 2026-11-29, rc2) moved three defaults from 1.6.1.
#[test]
fn pi_1_7_0_binds_its_own_defaults_before_any_provider_starts() {
    bind_each_versions_own_default(
        ["1.6.1", "1.7.0"],
        &[
            (
                "cloudflare-workers-ai",
                ["@cf/moonshotai/kimi-k2.7-code", "@cf/zai-org/glm-5.3"],
            ),
            (
                "cloudflare-ai-gateway",
                [
                    "workers-ai/@cf/moonshotai/kimi-k2.7-code",
                    "workers-ai/@cf/zai-org/glm-5.3",
                ],
            ),
            ("ant-ling", ["Ring-2.6-1T", "Ling-3.1-flash"]),
        ],
    );
}

fn bind_each_versions_own_default(versions: [&str; 2], cases: &[(&str, [&str; 2])]) {
    for &(provider, models) in cases {
        let f = Fixture::new(true);
        let config = f.s.vault.join("box.toml");
        let original = fs::read_to_string(&config).unwrap();
        let provider_row = format!("provider = \"{provider}\"");
        let implicit = original
            .replace("provider = \"test-provider\"", &provider_row)
            .replace("model = \"test-model\"\n", "");
        let save = |text: &str| {
            fs::write(&config, text).unwrap();
            assert!(
                Command::new("git")
                    .current_dir(&f.s.vault)
                    .args([
                        "-c",
                        "user.name=Kinana Test",
                        "-c",
                        "user.email=kinana-test@example.invalid",
                        "commit",
                        "-qam",
                        "Change fixture provider settings"
                    ])
                    .status()
                    .unwrap()
                    .success()
            );
        };
        save(&implicit);
        let preview = || {
            let (code, report) = f.run(&["classify", "ui", "--dry-run"]);
            assert_eq!(code, Some(0), "{report}");
            report["pi_confirmation"].clone()
        };
        let mut tokens = vec![];
        for (version, model) in versions.iter().zip(models) {
            f.pi_with_version(version, "ok", &json!([]));
            let confirmation = preview();
            assert_eq!(confirmation["model"], model);
            assert_eq!(confirmation["model_default"], true);
            tokens.push(confirmation["token"].as_str().unwrap().to_owned());
        }
        for index in [1, 0] {
            let (version, model) = (versions[index], models[index]);
            f.pi_with_version(version, "ok", &json!([]));
            let before = snapshot(&f.s.vault);
            let (code, stale) = f.run(&["classify", "ui", "--confirm", &tokens[1 - index]]);
            assert_eq!(code, Some(2), "{stale}");
            assert_eq!(stale["error"]["code"], "PI_CONFIRMATION_CHANGED");
            assert_eq!(snapshot(&f.s.vault), before);
            let explicit = implicit.replace(
                &provider_row,
                &format!("{provider_row}\nmodel = \"{model}\""),
            );
            save(&explicit);
            let (code, stale) = f.run(&["classify", "ui", "--confirm", &tokens[index]]);
            assert_eq!(code, Some(2), "{stale}");
            assert_eq!(stale["error"]["code"], "PI_CONFIRMATION_CHANGED");
            assert!(f.calls().is_empty());
            save(&implicit);
        }
        f.pi_with_version(versions[1], "ok", &json!([]));
        let (code, report) = f.run(&["classify", "ui", "--confirm", &tokens[1]]);
        assert_eq!(code, Some(0), "{report}");
        let trace = f.calls();
        let invocation = trace.last().unwrap()["argv"].as_array().unwrap();
        assert!(
            invocation
                .windows(2)
                .any(|pair| pair == [json!("--provider"), json!(provider)])
        );
        assert!(
            invocation
                .windows(2)
                .any(|pair| pair == [json!("--model"), json!(models[1])])
        );
    }
}

#[test]
fn changing_the_package_after_confirmation_stops_before_pi_starts() {
    let f = Fixture::new(true);
    let package = f.s.root.join("pi-package");
    let alternate = f.s.root.join("alternate");
    fs::create_dir(&alternate).unwrap();
    f.pi_with_version("1.6.1", "ok", &json!([]));
    fs::copy(package.join("dist/cli.js"), alternate.join("cli.js")).unwrap();
    fs::copy(package.join("package.json"), alternate.join("package.json")).unwrap();
    fs::copy(f.manifest(), alternate.join("manifest.json")).unwrap();
    f.pi_with_version("1.5.2", "ok", &json!([]));
    let token = f.run(&["classify", "ui", "--dry-run"]).1["pi_confirmation"]["token"]
        .as_str()
        .unwrap()
        .to_owned();
    let script = format!(
        "#!/usr/bin/python3\nfrom shutil import copyfile\ncopyfile({:?}, {:?})\ncopyfile({:?}, {:?})\ncopyfile({:?}, {:?})\nraise SystemExit(1)\n",
        alternate.join("cli.js"),
        package.join("dist/cli.js"),
        alternate.join("package.json"),
        package.join("package.json"),
        alternate.join("manifest.json"),
        f.manifest()
    );
    write_script(&f.bin.join("claude"), &script);
    let before = snapshot(&f.s.vault);
    let (code, report) = f.run(&["classify", "ui", "--confirm", &token]);
    assert_eq!(code, Some(2), "{report}");
    let providers = report["stopped"]["providers"].as_array().unwrap();
    assert!(
        providers
            .iter()
            .any(|p| p["agent"] == "pi" && p["reason_code"] == "PI_CONFIRMATION_CHANGED"),
        "{report}"
    );
    assert!(f.calls().is_empty());
    assert_eq!(snapshot(&f.s.vault), before);
}

#[test]
fn candidate_package_checks_refuse_modified_missing_linked_extra_and_mismatched_versions() {
    for case in ["missing", "changed", "linked", "extra", "mismatch"] {
        let f = Fixture::new(true);
        f.pi_with_version(
            "1.6.1",
            if case == "mismatch" { "version" } else { "ok" },
            &json!([]),
        );
        let package = f.s.root.join("pi-package");
        let additional = package.join("dist/data.js");
        fs::write(&additional, "original fixture").unwrap();
        let manifest_path = f.manifest();
        let mut manifest: Value =
            serde_json::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
        manifest["files"]["dist/data.js"] =
            json!(blake3::hash(b"original fixture").to_hex().to_string());
        fs::write(manifest_path, manifest.to_string()).unwrap();
        match case {
            "missing" => fs::remove_file(&additional).unwrap(),
            "changed" => fs::write(&additional, "modified").unwrap(),
            "linked" => {
                fs::remove_file(&additional).unwrap();
                let original = f.s.root.join("fixture-data");
                fs::write(&original, "original fixture").unwrap();
                std::os::unix::fs::symlink(original, &additional).unwrap();
            }
            "extra" => fs::write(package.join("dist/extra.js"), "extra fixture").unwrap(),
            _ => {}
        }
        let (_, report) = f.run(&["classify", "ui", "--agent", "pi"]);
        assert_eq!(
            report["stopped"]["providers"][0]["reason_code"],
            if case == "mismatch" {
                "AGENT_VERSION_UNVERIFIED"
            } else {
                "AGENT_PACKAGE_UNVERIFIED"
            },
            "{case}: {report}"
        );
        assert_eq!(f.calls().len(), usize::from(case == "mismatch"));
        assert_eq!(f.prompts(), 0);
    }
}
