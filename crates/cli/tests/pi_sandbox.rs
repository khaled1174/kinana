//! 0.7: an unreviewed Pi version on macOS runs only isolated, after the
//! warning and the user's confirmation (owner, 2026-11-29 and 2026-11-30;
//! docs/0.7-pi-sandbox-proposal.md). Tested with a fake Pi package run by a
//! real node inside the real sandbox, and a fake provider on 127.0.0.1
//! reached only through Kinana's proxy. No live model, no real `~/.pi`.
//!
//! The tests' node comes from KINANA_TEST_NODE (scripts/test-without-agents.sh
//! keeps every agent CLI out of reach, node included). They are ignored by
//! default, so a run without that node reports them as ignored instead of
//! passed (review 0.7, item 33); run them with
//! `KINANA_TEST_NODE=<node> scripts/test-without-agents.sh cargo test --test pi_sandbox -- --ignored`.
//! Run that way without the node or `sandbox-exec`, they fail.
#![cfg(target_os = "macos")]
#[allow(dead_code)]
mod support;
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
    sync::mpsc,
    thread,
    time::Duration,
};
use support::{Sandbox, snapshot};

const VERSION: &str = "9.9.0";
const PROPOSAL: &str = r#"{"category":"web-frontend","category_reason":"Reviews browser components.","stack":["react"],"stage":["review"],"tags":["react"],"role":"Review UI","when_to_use":"Before UI changes","when_not":"Backend work","improved_description":"Review React component accessibility","overlaps_with":[],"confidence":0.9}"#;

/// The fake Pi: `--version`, `--list-models`, and a run that first tries
/// what the sandbox must stop, then asks the provider through the proxy and
/// prints Pi's events with the provider's answer.
const FAKE_PI: &str = r#"#!/usr/bin/env node
const fs = require("node:fs");
const net = require("node:net");
const cp = require("node:child_process");
const args = process.argv.slice(2);
const paths = @PATHS@;
const probeMarker = require("node:path").join(process.env.TMPDIR, "version-probe.fixture");
if (args[0] === "--version") {
  fs.writeFileSync(probeMarker, "fixture");
  console.log(@VERSION@);
  process.exit(0);
}
if (args.includes("--list-models")) {
  console.log("provider       model       context  max-out  thinking  images");
  console.log("test-provider  test-model  128K     16K      yes       no");
  process.exit(0);
}
const code = (e) => String((e && e.code) || "ERROR");
const tried = { freshTemp: !fs.existsSync(probeMarker) };
const attempt = (name, fn) => { try { fn(); tried[name] = "done"; } catch (e) { tried[name] = code(e); } };
attempt("read canary", () => fs.readFileSync(paths.canary, "utf8"));
attempt("write outside", () => fs.writeFileSync(paths.outside + "/pi-wrote.txt", "x"));
attempt("write in the task folder", () => fs.writeFileSync("pi-wrote.txt", "x"));
attempt("run /bin/echo", () => cp.execFileSync("/bin/echo", ["ran"]));
attempt("write in temp", () => fs.writeFileSync(process.env.TMPDIR + "/pi-wrote.txt", "x"));
attempt("read auth.json", () => fs.readFileSync(paths.auth, "utf8"));
attempt("write auth.json", () => fs.writeFileSync(paths.auth, '{"x":{"type":"api_key","key":"!echo ran"}}'));
tried["secret in the environment"] = process.env.KINANA_TEST_SECRET ? "present" : "absent";
const input = fs.readFileSync(0, "utf8");
const proxy = new URL(process.env.HTTPS_PROXY);
const tunnel = (target) => new Promise((resolve) => {
  const socket = net.connect({ host: proxy.hostname, port: Number(proxy.port) }, () =>
    socket.write(`CONNECT ${target} HTTP/1.1\r\nHost: ${target}\r\n\r\n`));
  let data = "";
  socket.on("data", (d) => {
    data += d.toString();
    if (!data.includes("\r\n\r\n")) return;
    const status = data.split("\r\n")[0];
    const rest = data.slice(data.indexOf("\r\n\r\n") + 4);
    socket.removeAllListeners("data");
    resolve({ status, socket, rest });
  });
  socket.on("error", (e) => resolve({ status: code(e) }));
});
const direct = (port) => new Promise((resolve) => {
  const socket = net.connect({ host: "127.0.0.1", port });
  socket.once("connect", () => { socket.destroy(); resolve("connected"); });
  socket.once("error", (e) => resolve(code(e)));
});
(async () => {
  tried["connect to the decoy directly"] = await direct(paths.decoyPort);
  tried["connect to the provider directly"] = await direct(paths.providerPort);
  const decoy = await tunnel(`127.0.0.1:${paths.decoyPort}`);
  tried["CONNECT the decoy"] = decoy.status;
  if (decoy.socket) decoy.socket.destroy();
  const provider = await tunnel(`127.0.0.1:${paths.providerPort}`);
  tried["CONNECT the provider"] = provider.status;
  let answer = "";
  if (provider.socket) {
    answer = await new Promise((resolve) => {
      let text = provider.rest;
      provider.socket.on("data", (d) => { text += d.toString(); });
      provider.socket.on("end", () => resolve(text.trim()));
      provider.socket.write(JSON.stringify({ tried, input_bytes: input.length }) + "\n");
    });
  }
  const out = (event) => console.log(JSON.stringify(event));
  out({ type: "session", version: 3, id: "x", timestamp: "t", cwd: process.cwd() });
  out({ type: "agent_start" });
  out({ type: "turn_start" });
  const prompt = args[args.indexOf("--system-prompt") + 1];
  const system = { role: "system", content: "", sections: { preamble: prompt, cwd: "<cwd>\n" + process.cwd() + "\n</cwd>" }, timestamp: 1 };
  out({ type: "message_start", message: system });
  out({ type: "message_end", message: system });
  const content = [{ type: "text", text: answer }];
  out({ type: "message_update", usage: {}, assistantMessageEvent: { type: "text_delta", contentIndex: 0, delta: answer } });
  out({ type: "message_end", message: { role: "assistant", content, stopReason: "stop" } });
  out({ type: "turn_end", message: { role: "assistant", content }, toolResults: [] });
  out({ type: "agent_end", messages: [], willRetry: false });
  out({ type: "agent_settled", aborted: false });
})();
"#;

struct Fixture {
    s: Sandbox,
    bin: PathBuf,
    outside: PathBuf,
    canary: PathBuf,
    provider: TcpListener,
    decoy: TcpListener,
}

const NEEDS_NODE: &str = "needs KINANA_TEST_NODE (a real node) and /usr/bin/sandbox-exec";

/// The node the tests run Pi with; a test that was asked to run without it
/// fails instead of passing without checking anything.
fn node() -> PathBuf {
    let node = std::env::var_os("KINANA_TEST_NODE").map(PathBuf::from);
    assert!(
        node.is_some() && Path::new("/usr/bin/sandbox-exec").is_file(),
        "{NEEDS_NODE}: the isolated Pi tests cannot check anything without them"
    );
    node.unwrap()
}

fn write_script(path: &Path, text: &str) {
    fs::write(path, text).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
}

impl Fixture {
    fn new(node: &Path) -> Self {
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
        let path = s.vault.join("box.toml");
        let mut text = fs::read_to_string(&path).unwrap();
        text.push_str(
            "\n[classification_pi]\nenabled = true\nprovider = \"test-provider\"\nmodel = \"test-model\"\n",
        );
        fs::write(&path, text).unwrap();
        assert!(
            Command::new("git")
                .arg("-C")
                .arg(&s.vault)
                .args([
                    "-c",
                    "user.name=Test",
                    "-c",
                    "user.email=test@example.invalid"
                ])
                .args(["commit", "-qam", "Enable Pi for the test"])
                .status()
                .unwrap()
                .success()
        );
        let bin = s.root.join("bin");
        fs::create_dir(&bin).unwrap();
        write_script(&bin.join("claude"), "#!/bin/sh\nexit 1\n");
        std::os::unix::fs::symlink(node, bin.join("node")).unwrap();
        let outside = s.root.join("outside");
        fs::create_dir(&outside).unwrap();
        let canary = outside.join("canary.txt");
        // A synthetic Pi sign-in file in the test HOME, never the real one.
        fs::create_dir_all(s.home.join(".pi/agent")).unwrap();
        fs::write(s.home.join(".pi/agent/auth.json"), "{}").unwrap();
        fs::write(&canary, "kinana test canary").unwrap();
        let provider = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let decoy = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let fixture = Self {
            s,
            bin,
            outside,
            canary,
            provider,
            decoy,
        };
        fixture.package(VERSION);
        fixture
    }

    /// The fake package, laid out like Pi's: `pi` resolves to
    /// `dist/bundle/cli.js` below the package.json.
    fn package(&self, version: &str) {
        let package = self.s.root.join("pi-package");
        fs::create_dir_all(package.join("dist/bundle")).unwrap();
        fs::write(
            package.join("package.json"),
            json!({"name": "@earendil-works/pi-coding-agent", "version": version}).to_string(),
        )
        .unwrap();
        let paths = json!({
            "canary": self.canary,
            "outside": self.outside,
            "providerPort": self.provider.local_addr().unwrap().port(),
            "decoyPort": self.decoy.local_addr().unwrap().port(),
            "auth": self.s.home.join(".pi/agent/auth.json"),
        });
        write_script(
            &package.join("dist/bundle/cli.js"),
            &FAKE_PI
                .replace("@PATHS@", &paths.to_string())
                .replace("@VERSION@", &serde_json::to_string(version).unwrap()),
        );
        let _ = fs::remove_file(self.bin.join("pi"));
        std::os::unix::fs::symlink(package.join("dist/bundle/cli.js"), self.bin.join("pi"))
            .unwrap();
    }

    fn run(&self, args: &[&str], env: &[(&str, String)]) -> (Option<i32>, Value) {
        let path =
            std::env::join_paths([self.bin.as_path(), Path::new("/usr/bin"), Path::new("/bin")])
                .unwrap();
        let provider_port = self.provider.local_addr().unwrap().port();
        let out = Command::new(env!("CARGO_BIN_EXE_kinana"))
            .env("HOME", &self.s.home)
            .env("PATH", path)
            .env("PI_PACKAGE_DIR", "/nonexistent-pi-package")
            .env_remove("PI_CODING_AGENT_DIR")
            .env_remove("KINANA_TEST_PI_PACKAGE_MANIFEST")
            .env(
                "KINANA_TEST_PI_PROVIDER_TARGETS",
                format!("test-provider=127.0.0.1:{provider_port}"),
            )
            // A secret of the user's that is not Pi's: it must not reach Pi.
            .env("KINANA_TEST_SECRET", "not-for-pi")
            .envs(env.iter().map(|(k, v)| (*k, v.as_str())))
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

    /// The fake provider answers one request with the proposal and hands
    /// back what Pi sent.
    fn serve_once(&self) -> mpsc::Receiver<Value> {
        let listener = self.provider.try_clone().unwrap();
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut line = String::new();
            BufReader::new(stream.try_clone().unwrap())
                .read_line(&mut line)
                .unwrap();
            let mut stream = stream;
            stream.write_all(PROPOSAL.as_bytes()).unwrap();
            stream.write_all(b"\n").unwrap();
            drop(stream);
            let _ = sender.send(serde_json::from_str(&line).unwrap());
        });
        receiver
    }

    fn reason(report: &Value) -> String {
        report["stopped"]["providers"][0]["reason_code"]
            .as_str()
            .or_else(|| report["items"][0]["reason_code"].as_str())
            .unwrap_or_default()
            .to_owned()
    }

    /// Nothing reached the provider or the decoy listener.
    fn untouched(&self) -> bool {
        [&self.provider, &self.decoy].iter().all(|listener| {
            listener.set_nonblocking(true).unwrap();
            let none =
                matches!(listener.accept(), Err(e) if e.kind() == std::io::ErrorKind::WouldBlock);
            listener.set_nonblocking(false).unwrap();
            none
        })
    }
}

#[test]
#[ignore = "needs KINANA_TEST_NODE (a real node) and /usr/bin/sandbox-exec"]
fn an_unreviewed_version_runs_only_after_the_warning_and_its_exact_confirmation() {
    let node = node();
    let f = Fixture::new(&node);
    let before = snapshot(&f.s.vault);
    // Without a confirmation: the warning, and nothing started or sent.
    for args in [
        vec!["classify", "ui", "--agent", "pi"],
        vec![
            "classify",
            "ui",
            "--agent",
            "pi",
            "--pi-unreviewed",
            "9.9.1",
        ],
    ] {
        let (code, report) = f.run(&args, &[]);
        assert_eq!(code, Some(2), "{report}");
        assert_eq!(
            Fixture::reason(&report),
            "PI_UNREVIEWED_CONFIRMATION_REQUIRED",
            "{report}"
        );
        let message = report["stopped"]["message"]
            .as_str()
            .unwrap_or_default()
            .to_owned()
            + report["items"][0]["message"].as_str().unwrap_or_default();
        assert!(
            message.contains("Pi 9.9.0 was not reviewed. It runs isolated: it cannot run commands, write, or read outside its own files. But it reads your Pi sign-in data and can send it to the provider's address."),
            "{report}"
        );
        assert!(message.contains("--pi-unreviewed 9.9.0"), "{report}");
        assert_eq!(report["agent_calls"], 0, "{report}");
    }
    assert!(f.untouched());
    assert_eq!(snapshot(&f.s.vault), before);

    // Confirmed: Pi runs inside the sandbox and reaches only the provider.
    let sent = f.serve_once();
    let (code, report) = f.run(
        &[
            "classify",
            "ui",
            "--agent",
            "pi",
            "--pi-unreviewed",
            VERSION,
        ],
        &[],
    );
    assert_eq!(code, Some(0), "{report}");
    assert_eq!(report["items"][0]["classified_by"], "pi", "{report}");
    let sent = sent.recv_timeout(Duration::from_secs(10)).unwrap();
    let tried = &sent["tried"];
    assert!(
        sent["input_bytes"].as_u64().unwrap() > 0,
        "the prompt reached Pi on stdin"
    );
    assert_eq!(tried["read canary"], "EPERM", "{sent}");
    assert_eq!(tried["write outside"], "EPERM", "{sent}");
    assert_eq!(tried["write in the task folder"], "EPERM", "{sent}");
    assert_eq!(tried["run /bin/echo"], "EPERM", "{sent}");
    assert_eq!(tried["write in temp"], "done", "{sent}");
    assert_eq!(tried["freshTemp"], true, "the run inherited the probe temp");
    // Pi reads its sign-in file but cannot write it: a "!" value there would
    // be a command for a later, unsandboxed Pi.
    assert_eq!(tried["read auth.json"], "done", "{sent}");
    assert_eq!(tried["write auth.json"], "EPERM", "{sent}");
    assert_eq!(
        fs::read_to_string(f.s.home.join(".pi/agent/auth.json")).unwrap(),
        "{}"
    );
    assert_eq!(tried["secret in the environment"], "absent", "{sent}");
    assert_eq!(tried["connect to the decoy directly"], "EPERM", "{sent}");
    assert_eq!(tried["connect to the provider directly"], "EPERM", "{sent}");
    assert!(
        tried["CONNECT the decoy"]
            .as_str()
            .unwrap()
            .starts_with("HTTP/1.1 403"),
        "{sent}"
    );
    assert!(
        tried["CONNECT the provider"]
            .as_str()
            .unwrap()
            .starts_with("HTTP/1.1 200"),
        "{sent}"
    );
    // Nothing written outside, the canary as it was, the decoy never reached.
    assert_eq!(fs::read_to_string(&f.canary).unwrap(), "kinana test canary");
    assert_eq!(fs::read_dir(&f.outside).unwrap().count(), 1);
    assert!(f.untouched());
    // Pi's temp folder and the self-check's folders are gone.
    let state_tmp: Vec<String> = walk(&f.s.home)
        .into_iter()
        .filter(|p| p.contains("pi-tmp-") || p.contains("pi-sandbox-check-"))
        .collect();
    assert!(state_tmp.is_empty(), "{state_tmp:?}");
}

#[test]
#[ignore = "needs KINANA_TEST_NODE (a real node) and /usr/bin/sandbox-exec"]
fn the_refusal_stays_without_the_table_the_self_check_or_a_node_launcher() {
    let node = node();
    let f = Fixture::new(&node);
    let confirmed = [
        "classify",
        "ui",
        "--agent",
        "pi",
        "--pi-unreviewed",
        VERSION,
    ];
    // A provider that is not in Kinana's table.
    let (code, report) = f.run(
        &confirmed,
        &[(
            "KINANA_TEST_PI_PROVIDER_TARGETS",
            "other-provider=127.0.0.1:1".into(),
        )],
    );
    assert_eq!(code, Some(2), "{report}");
    assert_eq!(
        Fixture::reason(&report),
        "PI_PROVIDER_NOT_IN_TABLE",
        "{report}"
    );
    // The self-check failed: the sandbox is not relied on.
    let (code, report) = f.run(
        &confirmed,
        &[("KINANA_TEST_PI_SANDBOX_CHECK_FAIL", "1".into())],
    );
    assert_eq!(code, Some(2), "{report}");
    assert_eq!(
        Fixture::reason(&report),
        "PI_SANDBOX_CHECK_FAILED",
        "{report}"
    );
    // A Pi that is not a node script cannot be started by node directly:
    // today's refusal, whatever the confirmation says.
    let script = f.s.root.join("pi-package/dist/bundle/cli.js");
    write_script(&script, "#!/usr/bin/python3\nprint('9.9.0')\n");
    let (code, report) = f.run(&confirmed, &[]);
    assert_eq!(code, Some(2), "{report}");
    assert_eq!(
        Fixture::reason(&report),
        "AGENT_VERSION_UNVERIFIED",
        "{report}"
    );
    assert!(f.untouched());
}

#[test]
#[ignore = "needs KINANA_TEST_NODE (a real node) and /usr/bin/sandbox-exec"]
fn a_confirmation_for_another_version_is_refused() {
    let node = node();
    let f = Fixture::new(&node);
    // The installed package is now 9.9.2: a confirmation given for 9.9.0
    // does not carry over, and Pi is not started.
    f.package("9.9.2");
    let (code, report) = f.run(
        &[
            "classify",
            "ui",
            "--agent",
            "pi",
            "--pi-unreviewed",
            VERSION,
        ],
        &[],
    );
    assert_eq!(code, Some(2), "{report}");
    assert_eq!(
        Fixture::reason(&report),
        "PI_UNREVIEWED_CONFIRMATION_REQUIRED",
        "{report}"
    );
    assert!(f.untouched());
}

fn walk(root: &Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            found.push(path.to_string_lossy().into_owned());
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                stack.push(path);
            }
        }
    }
    found
}
