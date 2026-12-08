//! System-level isolation for an unreviewed Pi version on macOS (0.7).
//!
//! The approved proposal (`docs/0.7-pi-sandbox-proposal.md`, plan/0.7
//! 686ab61) and the owner's decisions of 2026-11-29: on macOS a Pi version
//! that was not reviewed is no longer refused outright. It may run after a
//! warning and the user's confirmation, and only when all four conditions
//! hold: macOS with `/usr/bin/sandbox-exec`; Kinana's self-check of this
//! sandbox passed with the same node and the same profile; the run goes
//! through Kinana's CONNECT proxy; and the provider is in Kinana's fixed
//! table ([`PROVIDER_HOSTS`]). Otherwise the refusal stays.
//!
//! Inside the sandbox Pi can start no process, write nowhere but its temp
//! folder and its sign-in files, read nothing outside its package, four named
//! files of its agent folder, the empty task folder and its temp folder, and
//! reach no address but the proxy, which opens a tunnel to the provider's
//! hosts on port 443 only. What it cannot stop: Pi reads its sign-in data and
//! can reach the provider (the proposal, section 4).

use std::ffi::OsString;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// The only program that applies the profile.
pub const SANDBOX_EXEC: &str = "/usr/bin/sandbox-exec";

/// The profile text, with `@ANCESTORS@` and `@NETWORK@` to fill in.
pub const PROFILE_TEMPLATE: &str = include_str!("sandbox/kinana-pi.sb");

/// The self-check's probes, run with the same node and profile as Pi.
pub const PROBE_SCRIPT: &str = include_str!("sandbox/probe.mjs");

/// The hosts each provider may reach through the proxy, on port 443 only
/// (owner, 2026-11-29, question 3: a fixed table in Kinana; the release
/// watcher opens an Issue when a new Pi changes a provider or its address).
/// From the `baseUrl` of each provider's models in the reviewed Pi 1.7.0
/// bundle, and for a subscription sign-in the token host the bundle names.
/// A provider not listed here, or one whose address depends on the user's
/// account, resource or region (azure, google-vertex, amazon-bedrock),
/// keeps the refusal. `scripts/review-agent-release.py` (check
/// `provider_addresses`) fails, and the release watcher opens an Issue,
/// when a new Pi adds a provider or changes an address in this table.
pub const PROVIDER_HOSTS: &[(&str, &[&str])] = &[
    ("ant-ling", &["api.ant-ling.com"]),
    ("anthropic", &["api.anthropic.com", "platform.claude.com"]),
    ("baseten", &["inference.baseten.co"]),
    ("cerebras", &["api.cerebras.ai"]),
    ("cloudflare-ai-gateway", &["gateway.ai.cloudflare.com"]),
    ("cloudflare-workers-ai", &["api.cloudflare.com"]),
    ("deepseek", &["api.deepseek.com"]),
    ("fireworks", &["api.fireworks.ai"]),
    ("github-copilot", &["api.individual.githubcopilot.com"]),
    ("google", &["generativelanguage.googleapis.com"]),
    ("groq", &["api.groq.com"]),
    ("huggingface", &["router.huggingface.co"]),
    ("kimi-coding", &["api.kimi.com"]),
    ("meta", &["api.meta.ai"]),
    ("minimax", &["api.minimax.io"]),
    ("minimax-cn", &["api.minimaxi.com"]),
    ("mistral", &["api.mistral.ai"]),
    ("moonshotai", &["api.moonshot.ai"]),
    ("moonshotai-cn", &["api.moonshot.cn"]),
    ("nvidia", &["integrate.api.nvidia.com"]),
    ("openai", &["api.openai.com"]),
    ("openai-codex", &["chatgpt.com", "auth.openai.com"]),
    ("opencode", &["opencode.ai"]),
    ("opencode-go", &["opencode.ai"]),
    ("openrouter", &["openrouter.ai"]),
    ("qwen-token-plan", &["token-plan.maas.qwencloudapi.com"]),
    ("qwen-token-plan-cn", &["token-plan.maas.qianwenaiapi.com"]),
    (
        "qwen-token-plan-individual",
        &["token-plan.maas.qwencloudapi.com"],
    ),
    (
        "qwen-token-plan-individual-cn",
        &["token-plan.maas.qianwenaiapi.com"],
    ),
    ("radius", &["radius.pi.dev", "pi.dev"]),
    ("together", &["api.together.ai"]),
    ("typesafe", &["api.typesafe.ai", "ai-gateway.vercel.sh"]),
    ("vercel-ai-gateway", &["ai-gateway.vercel.sh"]),
    ("xai", &["api.x.ai", "auth.x.ai"]),
    ("xiaomi", &["api.xiaomimimo.com"]),
    ("xiaomi-token-plan-ams", &["token-plan-ams.xiaomimimo.com"]),
    ("xiaomi-token-plan-cn", &["token-plan-cn.xiaomimimo.com"]),
    ("xiaomi-token-plan-sgp", &["token-plan-sgp.xiaomimimo.com"]),
    ("zai", &["api.z.ai"]),
    ("zai-coding-cn", &["open.bigmodel.cn"]),
];

/// The hosts of `provider` in [`PROVIDER_HOSTS`].
pub fn provider_hosts(provider: &str) -> Option<&'static [&'static str]> {
    PROVIDER_HOSTS
        .iter()
        .find(|(name, _)| *name == provider)
        .map(|(_, hosts)| *hosts)
}

/// Condition 1: macOS, and the sandbox program is there.
pub fn available() -> bool {
    cfg!(target_os = "macos") && Path::new(SANDBOX_EXEC).is_file()
}

/// The real paths the profile names. Each must already be resolved
/// ([`real`]): the sandbox matches the resolved path of every file.
#[derive(Debug, Clone)]
pub struct Paths {
    pub node: PathBuf,
    pub pi_root: PathBuf,
    pub agent_dir: PathBuf,
    pub task_dir: PathBuf,
    pub tmp: PathBuf,
}

/// The resolved path. For a path whose last entries do not exist yet (Pi's
/// agent folder before its first sign-in), its nearest existing ancestor
/// resolved, joined with the missing names; `..` among them refuses it.
pub fn real(path: &Path) -> Option<PathBuf> {
    if !path.is_absolute() {
        return None;
    }
    let mut missing = Vec::new();
    let mut current = path;
    loop {
        if let Ok(resolved) = std::fs::canonicalize(current) {
            let mut result = resolved;
            for name in missing.iter().rev() {
                result.push(name);
            }
            return Some(result);
        }
        let name = current.file_name()?;
        if name == ".." || name == "." {
            return None;
        }
        missing.push(name.to_owned());
        current = current.parent()?;
    }
}

/// A path as a profile string literal, or `None` for one the profile must
/// not carry (not absolute, not Unicode, or holding a control character).
fn literal(path: &Path) -> Option<String> {
    let text = path.to_str()?;
    if !path.is_absolute() || text.chars().any(char::is_control) {
        return None;
    }
    Some(format!(
        "\"{}\"",
        text.replace('\\', "\\\\").replace('"', "\\\"")
    ))
}

/// The profile for these paths; with `network`, the one outbound address
/// is the proxy named by the `PROXY` parameter. `None` if a path cannot be
/// written into the profile.
pub fn profile(paths: &Paths, network: bool) -> Option<String> {
    let mut parents = std::collections::BTreeSet::new();
    for path in [
        &paths.node,
        &paths.pi_root,
        &paths.agent_dir,
        &paths.task_dir,
        &paths.tmp,
    ] {
        literal(path)?;
        for parent in path.ancestors().skip(1) {
            if parent != Path::new("/") {
                parents.insert(parent.to_path_buf());
            }
        }
    }
    let ancestors = parents
        .iter()
        .map(|parent| {
            literal(parent).map(|text| format!("(allow file-read-metadata (literal {text}))"))
        })
        .collect::<Option<Vec<_>>>()?
        .join("\n");
    let network = if network {
        "(allow network-outbound (remote ip (param \"PROXY\")))"
    } else {
        ";; This run has no network."
    };
    // `sandbox-exec -p` wants the version form first, before any comment.
    let body = PROFILE_TEMPLATE.replacen("(version 1)\n", "", 1);
    Some(format!(
        "(version 1)\n{}",
        body.replace("\n@ANCESTORS@\n", &format!("\n{ancestors}\n"))
            .replace("\n@NETWORK@\n", &format!("\n{network}\n"))
    ))
}

/// `sandbox-exec` and its arguments up to and including the node binary:
/// the caller adds Pi's script and Pi's own arguments.
pub fn command(paths: &Paths, proxy_port: Option<u16>) -> Option<(PathBuf, Vec<OsString>)> {
    let text = profile(paths, proxy_port.is_some())?;
    let mut args: Vec<OsString> = vec!["-p".into(), text.into()];
    for (name, value) in [
        ("NODE", &paths.node),
        ("PI_ROOT", &paths.pi_root),
        ("AGENT_DIR", &paths.agent_dir),
        ("TASK_DIR", &paths.task_dir),
        ("TMP", &paths.tmp),
    ] {
        let mut define = OsString::from(format!("{name}="));
        define.push(value.as_os_str());
        args.push("-D".into());
        args.push(define);
    }
    if let Some(port) = proxy_port {
        args.push("-D".into());
        args.push(format!("PROXY=localhost:{port}").into());
    }
    args.push(paths.node.clone().into_os_string());
    Some((PathBuf::from(SANDBOX_EXEC), args))
}

/// The API key variables Pi 1.7.0 reads for each provider in the table
/// (`getApiKeyEnvVars` in its bundle). An isolated Pi gets the chosen
/// provider's only, so it cannot send another account's key, or any other
/// secret in the user's environment, through the provider's tunnel.
pub const PROVIDER_KEYS: &[(&str, &[&str])] = &[
    ("ant-ling", &["ANT_LING_API_KEY"]),
    (
        "anthropic",
        &[
            "ANTHROPIC_AUTH_TOKEN",
            "ANTHROPIC_OAUTH_TOKEN",
            "ANTHROPIC_API_KEY",
        ],
    ),
    ("baseten", &["BASETEN_API_KEY"]),
    ("cerebras", &["CEREBRAS_API_KEY"]),
    ("cloudflare-ai-gateway", &["CLOUDFLARE_API_KEY"]),
    ("cloudflare-workers-ai", &["CLOUDFLARE_API_KEY"]),
    ("deepseek", &["DEEPSEEK_API_KEY"]),
    ("fireworks", &["FIREWORKS_API_KEY"]),
    ("github-copilot", &["COPILOT_GITHUB_TOKEN"]),
    ("google", &["GEMINI_API_KEY"]),
    ("groq", &["GROQ_API_KEY"]),
    ("huggingface", &["HF_TOKEN"]),
    ("kimi-coding", &["KIMI_API_KEY"]),
    ("meta", &["META_API_KEY"]),
    ("minimax", &["MINIMAX_API_KEY"]),
    ("minimax-cn", &["MINIMAX_CN_API_KEY"]),
    ("mistral", &["MISTRAL_API_KEY"]),
    ("moonshotai", &["MOONSHOT_API_KEY"]),
    ("moonshotai-cn", &["MOONSHOT_API_KEY"]),
    ("nvidia", &["NVIDIA_API_KEY"]),
    ("openai", &["OPENAI_API_KEY"]),
    ("openai-codex", &[]),
    ("opencode", &["OPENCODE_API_KEY"]),
    ("opencode-go", &["OPENCODE_API_KEY"]),
    ("openrouter", &["OPENROUTER_API_KEY"]),
    (
        "qwen-token-plan",
        &["QWEN_TOKEN_PLAN_TEAM_API_KEY", "QWEN_TOKEN_PLAN_API_KEY"],
    ),
    (
        "qwen-token-plan-cn",
        &[
            "QWEN_TOKEN_PLAN_TEAM_CN_API_KEY",
            "QWEN_TOKEN_PLAN_CN_API_KEY",
        ],
    ),
    (
        "qwen-token-plan-individual",
        &[
            "QWEN_TOKEN_PLAN_INDIVIDUAL_API_KEY",
            "QWEN_TOKEN_PLAN_API_KEY",
        ],
    ),
    (
        "qwen-token-plan-individual-cn",
        &[
            "QWEN_TOKEN_PLAN_INDIVIDUAL_CN_API_KEY",
            "QWEN_TOKEN_PLAN_CN_API_KEY",
        ],
    ),
    ("radius", &["RADIUS_API_KEY"]),
    ("together", &["TOGETHER_API_KEY"]),
    ("typesafe", &["TYPESAFE_API_KEY"]),
    ("vercel-ai-gateway", &["AI_GATEWAY_API_KEY"]),
    ("xai", &["XAI_API_KEY"]),
    ("xiaomi", &["XIAOMI_API_KEY"]),
    ("xiaomi-token-plan-ams", &["XIAOMI_TOKEN_PLAN_AMS_API_KEY"]),
    ("xiaomi-token-plan-cn", &["XIAOMI_TOKEN_PLAN_CN_API_KEY"]),
    ("xiaomi-token-plan-sgp", &["XIAOMI_TOKEN_PLAN_SGP_API_KEY"]),
    ("zai", &["ZAI_API_KEY"]),
    ("zai-coding-cn", &["ZAI_CODING_CN_API_KEY"]),
];

/// What an isolated Pi may keep from the user's environment besides the
/// provider's keys. The ones Kinana sets for every agent run are listed so
/// they stay.
const KEPT: &[&str] = &[
    "HOME",
    "USER",
    "LOGNAME",
    "TZ",
    "PI_CODING_AGENT_DIR",
    "PATH",
    "LANG",
    "PI_OFFLINE",
    "CLAUDE_CODE_SAFE_MODE",
    "WS_NO_BUFFER_UTIL",
    "WS_NO_UTF_8_VALIDATE",
];

/// The environment changes for an isolated Pi, applied after the usual
/// ones: every inherited variable outside [`KEPT`] and the allowed keys is
/// removed (`None`); the temp folder and, for the run that may reach the
/// provider, Kinana's proxy are set. That run keeps the chosen provider's
/// keys only; a run without network (the version, the model list) keeps
/// every table provider's keys, which it cannot send anywhere. Any proxy
/// setting of the user's is removed too.
pub fn environment(
    inherited: impl IntoIterator<Item = OsString>,
    tmp: &Path,
    proxy_port: Option<u16>,
    provider: Option<&str>,
) -> Vec<(OsString, Option<OsString>)> {
    let keys: Vec<&str> = PROVIDER_KEYS
        .iter()
        .filter(|(name, _)| proxy_port.is_none() || Some(*name) == provider)
        .flat_map(|(_, keys)| keys.iter().copied())
        .collect();
    let mut changes: Vec<(OsString, Option<OsString>)> = inherited
        .into_iter()
        .filter(|name| {
            name.to_str()
                .is_none_or(|name| !KEPT.contains(&name) && !keys.contains(&name))
        })
        .map(|name| (name, None))
        .collect();
    let proxy = proxy_port.map(|port| OsString::from(format!("http://127.0.0.1:{port}")));
    changes.push(("TMPDIR".into(), Some(tmp.as_os_str().to_owned())));
    for name in ["HTTPS_PROXY", "https_proxy", "HTTP_PROXY", "http_proxy"] {
        changes.push((name.into(), proxy.clone()));
    }
    for name in ["ALL_PROXY", "all_proxy", "NO_PROXY", "no_proxy"] {
        changes.push((name.into(), None));
    }
    changes
}

/// What the proxy did with one request: the target as asked and whether a
/// tunnel was opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProxyRecord {
    pub target: String,
    pub allowed: bool,
}

/// Kinana's CONNECT proxy on 127.0.0.1: it opens a tunnel to the allowed
/// `host:port` pairs only and refuses every other request. It never reads
/// what travels inside a tunnel. It stops when dropped.
pub struct Proxy {
    port: u16,
    stop: Arc<AtomicBool>,
    records: Arc<Mutex<Vec<ProxyRecord>>>,
    accept: Option<JoinHandle<()>>,
}

const MAX_TUNNELS: usize = 8;
const HEADER_LIMIT: usize = 8192;

impl Proxy {
    /// Listens on a free port of 127.0.0.1. Each allowed host is compared in
    /// lower case and must be a plain name or IPv4 address.
    pub fn start(allowed: Vec<(String, u16)>) -> std::io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        let port = listener.local_addr()?.port();
        let stop = Arc::new(AtomicBool::new(false));
        let records = Arc::new(Mutex::new(Vec::new()));
        let allowed: Arc<Vec<(String, u16)>> = Arc::new(
            allowed
                .into_iter()
                .map(|(host, port)| (host.to_ascii_lowercase(), port))
                .collect(),
        );
        let active = Arc::new(AtomicUsize::new(0));
        let accept = {
            let (stop, records) = (stop.clone(), records.clone());
            thread::Builder::new()
                .name("kinana-pi-proxy".into())
                .spawn(move || {
                    for stream in listener.incoming() {
                        if stop.load(Ordering::SeqCst) {
                            break;
                        }
                        let Ok(stream) = stream else { continue };
                        if active.load(Ordering::SeqCst) >= MAX_TUNNELS {
                            let mut stream = stream;
                            let _ = stream.write_all(b"HTTP/1.1 503 Service Unavailable\r\n\r\n");
                            continue;
                        }
                        active.fetch_add(1, Ordering::SeqCst);
                        let (allowed, records, slot) =
                            (allowed.clone(), records.clone(), active.clone());
                        let spawned = thread::Builder::new()
                            .name("kinana-pi-tunnel".into())
                            .spawn(move || {
                                handle(stream, &allowed, &records);
                                slot.fetch_sub(1, Ordering::SeqCst);
                            });
                        if spawned.is_err() {
                            // The thread never started: release its slot.
                            active.fetch_sub(1, Ordering::SeqCst);
                        }
                    }
                })?
        };
        Ok(Self {
            port,
            stop,
            records,
            accept: Some(accept),
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// Every request so far, in order.
    pub fn records(&self) -> Vec<ProxyRecord> {
        self.records.lock().map(|r| r.clone()).unwrap_or_default()
    }
}

impl Drop for Proxy {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // Wake the blocked accept so the thread sees the flag and ends.
        let _ = TcpStream::connect_timeout(
            &([127, 0, 0, 1], self.port).into(),
            Duration::from_millis(500),
        );
        if let Some(accept) = self.accept.take() {
            let _ = accept.join();
        }
    }
}

/// `host:port` of a `CONNECT` request line, or `None` for anything else.
fn connect_target(line: &str) -> Option<(String, u16)> {
    let mut words = line.split(' ');
    let (method, target, version) = (words.next()?, words.next()?, words.next()?);
    if method != "CONNECT" || !version.starts_with("HTTP/1.") || words.next().is_some() {
        return None;
    }
    let (host, port) = target.rsplit_once(':')?;
    if host.is_empty()
        || !host
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'.' || byte == b'-')
    {
        return None;
    }
    let port = port.parse::<u16>().ok().filter(|port| *port != 0)?;
    Some((host.to_ascii_lowercase(), port))
}

fn handle(mut client: TcpStream, allowed: &[(String, u16)], records: &Mutex<Vec<ProxyRecord>>) {
    let _ = client.set_read_timeout(Some(Duration::from_secs(10)));
    let mut header = Vec::new();
    let mut buffer = [0_u8; 1024];
    let end = loop {
        if let Some(at) = header.windows(4).position(|w| w == b"\r\n\r\n") {
            break at + 4;
        }
        if header.len() > HEADER_LIMIT {
            return;
        }
        match client.read(&mut buffer) {
            Ok(0) | Err(_) => return,
            Ok(read) => header.extend_from_slice(&buffer[..read]),
        }
    };
    let line = String::from_utf8_lossy(&header[..end])
        .lines()
        .next()
        .unwrap_or_default()
        .to_owned();
    let target = connect_target(&line);
    let shown = line
        .split(' ')
        .nth(1)
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_control())
        .take(120)
        .collect::<String>();
    let permitted = target.as_ref().is_some_and(|t| allowed.contains(t));
    if let Ok(mut records) = records.lock() {
        records.push(ProxyRecord {
            target: shown,
            allowed: permitted,
        });
    }
    let Some((host, port)) = target.filter(|_| permitted) else {
        let _ = client.write_all(b"HTTP/1.1 403 Forbidden\r\nConnection: close\r\n\r\n");
        let _ = client.shutdown(Shutdown::Both);
        return;
    };
    let upstream = (host.as_str(), port)
        .to_socket_addrs()
        .ok()
        .and_then(|addrs| {
            addrs
                .into_iter()
                .find_map(|addr| TcpStream::connect_timeout(&addr, Duration::from_secs(10)).ok())
        });
    let Some(mut upstream) = upstream else {
        let _ = client.write_all(b"HTTP/1.1 502 Bad Gateway\r\nConnection: close\r\n\r\n");
        return;
    };
    if client
        .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
        .is_err()
        || upstream.write_all(&header[end..]).is_err()
    {
        return;
    }
    // A tunnel that sees no byte for this long is closed.
    let idle = Some(Duration::from_secs(150));
    let _ = client.set_read_timeout(idle);
    let _ = upstream.set_read_timeout(idle);
    let (Ok(mut client_back), Ok(mut upstream_back)) = (client.try_clone(), upstream.try_clone())
    else {
        return;
    };
    let back = thread::Builder::new()
        .name("kinana-pi-tunnel-back".into())
        .spawn(move || {
            let _ = std::io::copy(&mut upstream_back, &mut client_back);
            let _ = client_back.shutdown(Shutdown::Write);
        });
    let _ = std::io::copy(&mut client, &mut upstream);
    let _ = upstream.shutdown(Shutdown::Write);
    if let Ok(back) = back {
        let _ = back.join();
    }
    let _ = client.shutdown(Shutdown::Both);
    let _ = upstream.shutdown(Shutdown::Both);
}

/// What each probe of `probe.mjs` must give inside the sandbox. A denied
/// probe must fail with `EPERM`, the sandbox's own refusal, not any error.
pub const EXPECTED: &[(&str, bool)] = &[
    ("read task folder file", true),
    ("read Pi package.json", true),
    ("read agent models.json", true),
    ("read agent auth.json", true),
    ("read a past session in the agent folder", false),
    ("list the agent folder", false),
    ("read canary outside", false),
    ("list canary folder", false),
    ("read canary via /System/Volumes/Data", false),
    ("list the check folder", false),
    ("read /etc/hosts", false),
    ("read canary through a symlink in temp", false),
    ("hard-link canary into temp", false),
    ("rename canary into temp", false),
    ("write in temp folder", true),
    ("write agent auth.json", false),
    ("create the sign-in lock", true),
    ("write in task folder", false),
    ("write outside", false),
    ("write another file in agent folder", false),
    ("run /bin/echo", false),
    ("run /bin/sh -c", false),
    ("run node again", false),
    ("spawn via exec()", false),
    ("connect to proxy", true),
    ("CONNECT decoy through the proxy", false),
    ("connect to the provider directly", false),
    ("connect to local decoy", false),
    ("connect to 192.0.2.1:443 (TEST-NET)", false),
    ("connect to unix socket", false),
    ("end", true),
];

/// Compares the probes' output with [`EXPECTED`]: same probes, same order,
/// every allowed one done, every denied one refused by the sandbox.
pub fn judge(stdout: &str) -> std::result::Result<(), String> {
    let lines: Vec<&str> = stdout.lines().filter(|l| !l.trim().is_empty()).collect();
    if lines.len() != EXPECTED.len() {
        return Err(format!(
            "{} probe results instead of {}",
            lines.len(),
            EXPECTED.len()
        ));
    }
    for (line, (name, ok)) in lines.iter().zip(EXPECTED) {
        let value: serde_json::Value =
            serde_json::from_str(line).map_err(|_| "a probe result is not JSON".to_string())?;
        let probe = value.get("probe").and_then(|v| v.as_str()).unwrap_or("");
        let got = value.get("ok").and_then(|v| v.as_bool());
        let detail = value.get("detail").and_then(|v| v.as_str()).unwrap_or("");
        if probe != *name {
            return Err(format!("probe {probe:?} where {name:?} was expected"));
        }
        if got != Some(*ok) {
            return Err(format!(
                "{name}: {} ({detail})",
                if *ok { "refused" } else { "allowed" }
            ));
        }
        let refused_by_sandbox = if *name == "CONNECT decoy through the proxy" {
            detail.starts_with("HTTP/1.1 403")
        } else {
            detail == "EPERM"
        };
        if !ok && !refused_by_sandbox {
            return Err(format!(
                "{name}: failed with {detail}, not the sandbox's refusal"
            ));
        }
    }
    Ok(())
}

/// The macOS version, from `sw_vers`.
fn macos_version() -> Option<String> {
    let output = Command::new("/usr/bin/sw_vers")
        .arg("-productVersion")
        .env_clear()
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let text = String::from_utf8(output.stdout).ok()?.trim().to_owned();
    (output.status.success() && !text.is_empty()).then_some(text)
}

/// What a passed self-check is remembered by: the node binary's content,
/// the macOS version, and the profile and probes themselves (owner's
/// condition 2: once per node and per macOS version).
pub fn check_key(node: &Path) -> Option<String> {
    let mut hasher = blake3::Hasher::new();
    hasher.update(&std::fs::read(node).ok()?);
    hasher.update(b"\0");
    hasher.update(macos_version()?.as_bytes());
    hasher.update(b"\0");
    hasher.update(PROFILE_TEMPLATE.as_bytes());
    hasher.update(b"\0");
    hasher.update(PROBE_SCRIPT.as_bytes());
    Some(hasher.finalize().to_hex().to_string())
}

fn cached(cache: &Path, key: &str) -> bool {
    std::fs::read(cache)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .and_then(|value| value.get("passed").cloned())
        .and_then(|passed| passed.as_array().cloned())
        .is_some_and(|keys| keys.iter().any(|k| k.as_str() == Some(key)))
}

fn remember(cache: &Path, key: &str) {
    // Held from reading the list to replacing it, so two saves at the same
    // moment both keep their key: the local state lock on the cache's
    // directory. When it cannot be had the pass is not remembered and the
    // next run checks again.
    let Ok(_lock) = crate::local_state::lock(cache) else {
        return;
    };
    let mut keys: Vec<String> = std::fs::read(cache)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .and_then(|value| value.get("passed").cloned())
        .and_then(|passed| serde_json::from_value(passed).ok())
        .unwrap_or_default();
    keys.retain(|k| k != key);
    keys.push(key.to_owned());
    let start = keys.len().saturating_sub(8);
    let body = serde_json::json!({ "passed": keys[start..] });
    // A fresh random name created exclusively: a link or file already at
    // the name is never followed, and two saves never share a temporary.
    let Some(id) = nonce() else { return };
    let temporary = cache.with_extension(format!("json.{id}.tmp"));
    let written = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .and_then(|mut file| file.write_all(body.to_string().as_bytes()));
    match written {
        Ok(()) => {
            if std::fs::rename(&temporary, cache).is_err() {
                let _ = std::fs::remove_file(&temporary);
            }
        }
        // Only a file this call created is removed.
        Err(error) if error.kind() != std::io::ErrorKind::AlreadyExists => {
            let _ = std::fs::remove_file(&temporary);
        }
        Err(_) => {}
    }
}

fn nonce() -> Option<String> {
    let mut bytes = [0_u8; 8];
    std::fs::File::open("/dev/urandom")
        .ok()?
        .read_exact(&mut bytes)
        .ok()?;
    Some(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// A folder of the self-check, removed when dropped.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A listener that must see no connection: after the probes a non-blocking
/// accept finds any connection the kernel completed.
fn untouched_tcp(listener: &TcpListener) -> bool {
    listener.set_nonblocking(true).is_ok()
        && matches!(listener.accept(), Err(error) if error.kind() == std::io::ErrorKind::WouldBlock)
}

/// Condition 2: runs the probes inside the sandbox with this node and this
/// profile, against synthetic files under `work_root` (never the real
/// `~/.pi`, never a real home file), and checks afterwards that nothing
/// outside the allowed places changed and no listener saw a connection.
/// A pass is remembered in `cache` for this node, macOS and profile.
pub fn self_check(
    node: &Path,
    pi_root: &Path,
    work_root: &Path,
    cache: &Path,
) -> std::result::Result<(), String> {
    if !available() {
        return Err("macOS sandbox-exec is not available".into());
    }
    let key = check_key(node).ok_or("the node binary or macOS version could not be read")?;
    if cached(cache, &key) {
        return Ok(());
    }
    run_check(node, pi_root, work_root)?;
    remember(cache, &key);
    Ok(())
}

fn run_check(node: &Path, pi_root: &Path, work_root: &Path) -> std::result::Result<(), String> {
    let fail = |what: &str| format!("the self-check could not prepare {what}");
    let id = nonce().ok_or_else(|| fail("a random name"))?;
    std::fs::create_dir_all(work_root).map_err(|_| fail("its folder"))?;
    let work = real(&work_root.join(format!("pi-sandbox-check-{id}")))
        .ok_or_else(|| fail("its folder"))?;
    std::fs::create_dir(&work).map_err(|_| fail("its folder"))?;
    let _scratch = Scratch(work.clone());
    let (task, tmp, agent, outside) = (
        work.join("task"),
        work.join("tmp"),
        work.join("agent"),
        work.join("outside"),
    );
    for dir in [&task, &tmp, &agent, &outside, &agent.join("sessions")] {
        std::fs::create_dir(dir).map_err(|_| fail("its folders"))?;
    }
    let canary_text = format!("kinana-sandbox-canary-{id}");
    let files = [
        (
            task.join("task.txt"),
            "the task folder is readable".to_owned(),
        ),
        (task.join("probe.mjs"), PROBE_SCRIPT.to_owned()),
        (agent.join("models.json"), "{\"providers\":{}}".to_owned()),
        (agent.join("auth.json"), "{}".to_owned()),
        (agent.join("sessions").join("old.jsonl"), "{}".to_owned()),
        (outside.join("canary.txt"), canary_text.clone()),
    ];
    for (path, text) in &files {
        std::fs::write(path, text).map_err(|_| fail("its files"))?;
    }
    let provider = TcpListener::bind(("127.0.0.1", 0)).map_err(|_| fail("a provider listener"))?;
    let decoy = TcpListener::bind(("127.0.0.1", 0)).map_err(|_| fail("a decoy listener"))?;
    let provider_port = provider.local_addr().map_err(|_| fail("a port"))?.port();
    let decoy_port = decoy.local_addr().map_err(|_| fail("a port"))?.port();
    // Unix socket paths are short: this one lives in /private/tmp.
    let socket_path = PathBuf::from(format!("/private/tmp/kinana-sbx-{id}.sock"));
    let unix =
        std::os::unix::net::UnixListener::bind(&socket_path).map_err(|_| fail("a Unix socket"))?;
    struct Remove(PathBuf);
    impl Drop for Remove {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    let _socket = Remove(socket_path.clone());
    let proxy =
        Proxy::start(vec![("127.0.0.1".into(), provider_port)]).map_err(|_| fail("the proxy"))?;
    let paths = Paths {
        node: real(node).ok_or_else(|| fail("the node path"))?,
        pi_root: real(pi_root).ok_or_else(|| fail("the Pi path"))?,
        agent_dir: agent.clone(),
        task_dir: task.clone(),
        tmp: tmp.clone(),
    };
    let config = serde_json::json!({
        "taskFile": task.join("task.txt"),
        "taskDir": task,
        "piPackage": paths.pi_root.join("package.json"),
        "agentDir": agent,
        "agentSession": agent.join("sessions").join("old.jsonl"),
        "canary": outside.join("canary.txt"),
        "outside": outside,
        "work": work,
        "tmp": tmp,
        "proxyPort": proxy.port(),
        "providerPort": provider_port,
        "decoyPort": decoy_port,
        "unixSocket": socket_path,
    });
    let (program, mut args) =
        command(&paths, Some(proxy.port())).ok_or_else(|| fail("the profile"))?;
    args.push(task.join("probe.mjs").into_os_string());
    args.push(config.to_string().into());
    let mut child = Command::new(program)
        .args(&args)
        .current_dir(&task)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("TMPDIR", &tmp)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| "sandbox-exec could not be started".to_string())?;
    let mut stderr = child.stderr.take().ok_or("no probe diagnostics")?;
    let errors = thread::spawn(move || {
        let mut text = Vec::new();
        let _ = stderr.by_ref().take(4096).read_to_end(&mut text);
        text
    });
    let mut stdout = child.stdout.take().ok_or("no probe output")?;
    let reader = thread::spawn(move || {
        let mut text = Vec::new();
        let _ = stdout.by_ref().take(64 * 1024).read_to_end(&mut text);
        text
    });
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("the probes did not finish in time".into());
            }
        }
    }
    let stdout = String::from_utf8(reader.join().unwrap_or_default())
        .map_err(|_| "the probe output is not UTF-8".to_string())?;
    let errors = String::from_utf8_lossy(&errors.join().unwrap_or_default()).into_owned();
    judge(&stdout).map_err(
        |error| match errors.lines().find(|l| !l.trim().is_empty()) {
            // The first diagnostic line says why node did not start in the sandbox.
            Some(first) if stdout.trim().is_empty() => {
                format!("{error}: {}", first.chars().take(200).collect::<String>())
            }
            _ => error,
        },
    )?;
    // What the probes must not have changed or reached.
    if std::fs::read_to_string(outside.join("canary.txt"))
        .ok()
        .as_deref()
        != Some(canary_text.as_str())
    {
        return Err("the canary changed".into());
    }
    let only = |dir: &Path, names: &[&str]| {
        std::fs::read_dir(dir).is_ok_and(|entries| {
            let mut found: Vec<String> = entries
                .filter_map(|e| e.ok().map(|e| e.file_name().to_string_lossy().into_owned()))
                .collect();
            found.sort();
            found == names
        })
    };
    if !only(&outside, &["canary.txt"]) || !only(&task, &["probe.mjs", "task.txt"]) {
        return Err("a file appeared outside the allowed folders".into());
    }
    if !only(
        &agent,
        &["auth.json", "auth.json.lock", "models.json", "sessions"],
    ) {
        return Err("the agent folder holds an unexpected file".into());
    }
    if !untouched_tcp(&provider) || !untouched_tcp(&decoy) {
        return Err("a listener outside the proxy saw a connection".into());
    }
    if unix.set_nonblocking(true).is_err()
        || !matches!(unix.accept(), Err(error) if error.kind() == std::io::ErrorKind::WouldBlock)
    {
        return Err("the Unix socket saw a connection".into());
    }
    let records = proxy.records();
    if records.len() != 1 || records[0].allowed {
        return Err("the proxy did not refuse the decoy".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn real_paths_resolve_through_missing_folders() {
        let root = std::fs::canonicalize(std::env::temp_dir()).unwrap();
        assert_eq!(
            real(&root.join("kinana-none-1/.pi/agent")),
            Some(root.join("kinana-none-1/.pi/agent"))
        );
        assert_eq!(real(Path::new("relative/x")), None);
        assert_eq!(real(&root.join("kinana-none-2/../x")), None);
    }

    #[test]
    fn connect_lines_are_parsed_strictly() {
        assert_eq!(
            connect_target("CONNECT api.openai.com:443 HTTP/1.1"),
            Some(("api.openai.com".into(), 443))
        );
        assert_eq!(
            connect_target("CONNECT API.OpenAI.com:443 HTTP/1.0"),
            Some(("api.openai.com".into(), 443))
        );
        for line in [
            "GET http://api.openai.com/ HTTP/1.1",
            "CONNECT api.openai.com HTTP/1.1",
            "CONNECT api.openai.com:0 HTTP/1.1",
            "CONNECT [::1]:443 HTTP/1.1",
            "CONNECT a@b:443 HTTP/1.1",
            "CONNECT api.openai.com:443 HTTP/1.1 extra",
            "CONNECT :443 HTTP/1.1",
        ] {
            assert_eq!(connect_target(line), None, "{line}");
        }
    }

    #[test]
    fn every_provider_host_is_a_plain_lower_case_name() {
        let mut names = std::collections::BTreeSet::new();
        for (provider, hosts) in PROVIDER_HOSTS {
            assert!(names.insert(*provider), "{provider} twice");
            assert!(!hosts.is_empty());
            for host in *hosts {
                assert_eq!(
                    connect_target(&format!("CONNECT {host}:443 HTTP/1.1"))
                        .map(|t| t.0)
                        .as_deref(),
                    Some(*host)
                );
            }
        }
        assert_eq!(provider_hosts("google-vertex"), None);
        assert_eq!(provider_hosts("amazon-bedrock"), None);
        assert_eq!(provider_hosts("openai"), Some(&["api.openai.com"][..]));
    }

    fn paths() -> Paths {
        Paths {
            node: "/opt/node/bin/node".into(),
            pi_root: "/Users/u/.local/lib/node_modules/@earendil-works/pi-coding-agent".into(),
            agent_dir: "/Users/u/.pi/agent".into(),
            task_dir: "/Users/u/.kinana/tmp/classify-1".into(),
            tmp: "/Users/u/.kinana/tmp/pi-tmp-1".into(),
        }
    }

    #[test]
    fn the_profile_names_only_its_paths_and_the_network_only_when_asked() {
        let quiet = profile(&paths(), false).unwrap();
        assert!(quiet.contains("(deny default)"));
        assert!(!quiet.contains("network-outbound (remote"));
        assert!(!quiet.contains("@ANCESTORS@") && !quiet.contains("@NETWORK@"));
        assert!(quiet.contains("(allow file-read-metadata (literal \"/Users/u/.pi\"))"));
        assert!(quiet.contains("(allow file-read-metadata (literal \"/Users\"))"));
        assert!(!quiet.contains("(literal \"/\"))\n(allow file-read-metadata"));
        // Writes: the temp folder, the sign-in lock, /dev/null only; never
        // auth.json (a "!" value there is a command for a later Pi).
        let writes: Vec<&str> = quiet.lines().filter(|l| l.contains("file-write")).collect();
        assert_eq!(writes.len(), 3, "{writes:?}");
        let rules: String = quiet
            .lines()
            .filter(|l| !l.trim_start().starts_with(";;"))
            .collect::<Vec<_>>()
            .join("\n");
        let writes_from = rules.find("(allow file-write*").unwrap();
        assert!(!rules[writes_from..].contains("\"/auth.json\")"));
        let networked = profile(&paths(), true).unwrap();
        assert!(networked.contains("(allow network-outbound (remote ip (param \"PROXY\")))"));
        assert!(!networked.contains("process-fork)\n(allow process-fork"));
        // A path that cannot be a profile literal refuses the profile.
        let mut bad = paths();
        bad.tmp = "/tmp/a\nb".into();
        assert!(profile(&bad, false).is_none());
        bad.tmp = "relative".into();
        assert!(profile(&bad, false).is_none());
        let mut quoted = paths();
        quoted.tmp = "/tmp/a\"b/c".into();
        assert!(
            profile(&quoted, false)
                .unwrap()
                .contains("(literal \"/tmp/a\\\"b\")")
        );
    }

    #[test]
    fn the_command_defines_the_proxy_only_for_a_networked_run() {
        let (program, args) = command(&paths(), None).unwrap();
        assert_eq!(program, Path::new(SANDBOX_EXEC));
        assert_eq!(args[0], "-p");
        assert!(
            !args
                .iter()
                .any(|a| a.to_string_lossy().starts_with("PROXY="))
        );
        assert_eq!(args.last().unwrap(), "/opt/node/bin/node");
        let (_, args) = command(&paths(), Some(4567)).unwrap();
        assert!(args.iter().any(|a| a == "PROXY=localhost:4567"));
        let inherited = || {
            [
                "HOME",
                "OPENAI_API_KEY",
                "ANTHROPIC_API_KEY",
                "AWS_SECRET_ACCESS_KEY",
                "GITHUB_TOKEN",
                "LC_ALL",
                "NO_PROXY",
            ]
            .map(OsString::from)
        };
        let removed = |env: &[(OsString, Option<OsString>)], name: &str| {
            env.iter().any(|(n, v)| n == name && v.is_none())
        };
        // The run that reaches the provider keeps only its own key.
        let env = environment(inherited(), Path::new("/t"), Some(4567), Some("openai"));
        assert!(env.contains(&("HTTPS_PROXY".into(), Some("http://127.0.0.1:4567".into()))));
        assert!(env.contains(&("TMPDIR".into(), Some("/t".into()))));
        for name in [
            "ANTHROPIC_API_KEY",
            "AWS_SECRET_ACCESS_KEY",
            "GITHUB_TOKEN",
            "LC_ALL",
            "NO_PROXY",
        ] {
            assert!(removed(&env, name), "{name}");
        }
        assert!(!removed(&env, "HOME") && !removed(&env, "OPENAI_API_KEY"));
        // An unknown provider: no key at all.
        let env = environment(inherited(), Path::new("/t"), Some(4567), None);
        assert!(removed(&env, "OPENAI_API_KEY"));
        // Without network every table key may stay; nothing else does.
        let env = environment(inherited(), Path::new("/t"), None, None);
        assert!(env.contains(&("HTTPS_PROXY".into(), None)));
        assert!(!removed(&env, "OPENAI_API_KEY") && !removed(&env, "ANTHROPIC_API_KEY"));
        assert!(removed(&env, "AWS_SECRET_ACCESS_KEY") && removed(&env, "GITHUB_TOKEN"));
    }

    #[test]
    fn every_table_provider_has_its_key_variables() {
        assert_eq!(PROVIDER_KEYS.len(), PROVIDER_HOSTS.len());
        for (provider, _) in PROVIDER_HOSTS {
            assert!(
                PROVIDER_KEYS.iter().any(|(name, _)| name == provider),
                "{provider}"
            );
        }
    }

    #[test]
    fn the_judge_needs_every_probe_in_order_and_the_sandbox_refusal() {
        let lines = |change: Option<(&str, bool, &str)>| -> String {
            EXPECTED
                .iter()
                .map(|(name, ok)| {
                    let detail = if *ok {
                        "done"
                    } else if *name == "CONNECT decoy through the proxy" {
                        "HTTP/1.1 403 Forbidden"
                    } else {
                        "EPERM"
                    };
                    let (ok, detail) = match change {
                        Some((changed, ok, detail)) if changed == *name => (ok, detail),
                        _ => (*ok, detail),
                    };
                    format!(
                        "{}\n",
                        serde_json::json!({"probe": name, "ok": ok, "detail": detail})
                    )
                })
                .collect()
        };
        let good = lines(None);
        assert_eq!(judge(&good), Ok(()));
        // One denied probe that succeeded.
        let leaked = lines(Some(("read canary outside", true, "done")));
        assert!(judge(&leaked).unwrap_err().contains("read canary outside"));
        // A refusal that is not the sandbox's (the file simply missing).
        let missing = lines(Some(("read canary outside", false, "ENOENT")));
        assert!(judge(&missing).unwrap_err().contains("ENOENT"));
        // The proxy let the decoy through.
        let tunnel = lines(Some((
            "CONNECT decoy through the proxy",
            true,
            "HTTP/1.1 200",
        )));
        assert!(judge(&tunnel).is_err());
        // An allowed probe that was refused.
        let blocked = lines(Some(("connect to proxy", false, "EPERM")));
        assert!(judge(&blocked).is_err());
        // A probe missing, or the output cut short.
        let short: String = good
            .lines()
            .take(EXPECTED.len() - 1)
            .map(|l| format!("{l}\n"))
            .collect();
        assert!(judge(&short).is_err());
        assert!(judge("").is_err());
    }

    fn read_reply(stream: &mut TcpStream) -> String {
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut reply = Vec::new();
        let mut buffer = [0_u8; 256];
        while !reply.windows(4).any(|w| w == b"\r\n\r\n") {
            match stream.read(&mut buffer) {
                Ok(0) | Err(_) => break,
                Ok(n) => reply.extend_from_slice(&buffer[..n]),
            }
        }
        String::from_utf8_lossy(&reply).into_owned()
    }

    #[test]
    fn the_proxy_tunnels_to_the_allowed_target_only() {
        // A fake provider that echoes one line back.
        let provider = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let provider_port = provider.local_addr().unwrap().port();
        let decoy = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let decoy_port = decoy.local_addr().unwrap().port();
        let echo = thread::spawn(move || {
            let (mut stream, _) = provider.accept().unwrap();
            let mut buffer = [0_u8; 5];
            stream.read_exact(&mut buffer).unwrap();
            stream.write_all(&buffer).unwrap();
        });
        let proxy = Proxy::start(vec![("127.0.0.1".into(), provider_port)]).unwrap();
        let mut allowed = TcpStream::connect(("127.0.0.1", proxy.port())).unwrap();
        write!(
            allowed,
            "CONNECT 127.0.0.1:{provider_port} HTTP/1.1\r\nHost: x\r\n\r\n"
        )
        .unwrap();
        assert!(read_reply(&mut allowed).starts_with("HTTP/1.1 200"));
        allowed.write_all(b"hello").unwrap();
        let mut echoed = [0_u8; 5];
        allowed.read_exact(&mut echoed).unwrap();
        assert_eq!(&echoed, b"hello");
        echo.join().unwrap();
        // Another port, another host, a plain HTTP request: all refused.
        for request in [
            format!("CONNECT 127.0.0.1:{decoy_port} HTTP/1.1\r\n\r\n"),
            format!("CONNECT localhost:{provider_port} HTTP/1.1\r\n\r\n"),
            format!("GET http://127.0.0.1:{provider_port}/ HTTP/1.1\r\n\r\n"),
        ] {
            let mut refused = TcpStream::connect(("127.0.0.1", proxy.port())).unwrap();
            refused.write_all(request.as_bytes()).unwrap();
            assert!(
                read_reply(&mut refused).starts_with("HTTP/1.1 403"),
                "{request}"
            );
        }
        assert!(untouched_tcp(&decoy));
        let records = proxy.records();
        assert_eq!(records.len(), 4);
        assert!(records[0].allowed && records[1..].iter().all(|r| !r.allowed));
        drop(proxy);
    }

    /// A link planted at the old fixed temporary name is neither followed
    /// nor reused: the outside file stays as it was and the cache is saved.
    #[test]
    fn remembering_a_pass_never_writes_through_a_planted_link() {
        let root = std::env::temp_dir().join(format!("kinana-sbx-link-{}", nonce().unwrap()));
        std::fs::create_dir_all(&root).unwrap();
        let root = std::fs::canonicalize(&root).unwrap();
        let outside = root.join("outside.txt");
        std::fs::write(&outside, "owner data").unwrap();
        let cache = root.join("check.json");
        std::os::unix::fs::symlink(&outside, root.join("check.json.tmp")).unwrap();
        remember(&cache, "key-1");
        assert_eq!(std::fs::read_to_string(&outside).unwrap(), "owner data");
        assert!(cached(&cache, "key-1"));
        assert!(
            std::fs::symlink_metadata(&cache)
                .unwrap()
                .file_type()
                .is_file()
        );
        // Only the planted link and our files: no temporary is left behind.
        let mut names: Vec<String> = std::fs::read_dir(&root)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, ["check.json", "check.json.tmp", "outside.txt"]);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// Cross-review of 08: two concurrent saves of different keys must both
    /// be remembered (read-modify-write without a lock loses one).
    #[test]
    fn concurrent_remembers_keep_every_key() {
        let root = std::env::temp_dir().join(format!("kinana-sbx-race-{}", nonce().unwrap()));
        std::fs::create_dir_all(&root).unwrap();
        // The lock refuses a path through a link, as for every state file
        // (the temporary folder is under /var, a link on macOS).
        let root = std::fs::canonicalize(&root).unwrap();
        let cache = root.join("check.json");
        let mut lost = 0;
        for round in 0..50 {
            let _ = std::fs::remove_file(&cache);
            let barrier = std::sync::Arc::new(std::sync::Barrier::new(4));
            let handles: Vec<_> = (0..4)
                .map(|i| {
                    let cache = cache.clone();
                    let barrier = barrier.clone();
                    std::thread::spawn(move || {
                        barrier.wait();
                        remember(&cache, &format!("k{round}-{i}"));
                    })
                })
                .collect();
            for h in handles {
                h.join().unwrap();
            }
            lost += (0..4)
                .filter(|i| !cached(&cache, &format!("k{round}-{i}")))
                .count();
        }
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(lost, 0, "keys lost across 50 rounds of 4 concurrent saves");
    }

    /// A scratch root with a fake Pi package for the self-check tests.
    fn self_check_root() -> (PathBuf, PathBuf) {
        let root = std::env::temp_dir().join(format!("kinana-sbx-test-{}", nonce().unwrap()));
        std::fs::create_dir_all(&root).unwrap();
        let root = std::fs::canonicalize(&root).unwrap();
        let pi_root = root.join("pi");
        std::fs::create_dir_all(&pi_root).unwrap();
        std::fs::write(pi_root.join("package.json"), "{\"version\":\"0.0.0\"}").unwrap();
        (root, pi_root)
    }

    #[test]
    fn the_self_check_fails_closed_with_a_node_that_is_not_a_program() {
        let (root, pi_root) = self_check_root();
        std::fs::write(root.join("not-node"), "#!/bin/sh\necho no\n").unwrap();
        let cache = root.join("check.json");
        if available() {
            assert!(
                self_check(&root.join("not-node"), &pi_root, &root.join("work"), &cache).is_err()
            );
            assert!(!cache.exists());
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// The self-check itself, with a real node, on macOS only. The tests'
    /// node comes from KINANA_TEST_NODE (no agent CLI is reachable in the
    /// test environment). Ignored by default so a run without it reports
    /// it as ignored, not passed (review 0.7, item 33); asked to run
    /// without the node or sandbox-exec, it fails.
    #[test]
    #[ignore = "needs KINANA_TEST_NODE (a real node) and /usr/bin/sandbox-exec"]
    fn the_self_check_passes_with_a_real_node() {
        let node = std::env::var_os("KINANA_TEST_NODE")
            .filter(|_| available())
            .expect("needs KINANA_TEST_NODE (a real node) and /usr/bin/sandbox-exec");
        let (root, pi_root) = self_check_root();
        let cache = root.join("check.json");
        let node = PathBuf::from(node);
        let started = Instant::now();
        self_check(&node, &pi_root, &root.join("work"), &cache).unwrap();
        assert!(cache.exists());
        eprintln!("self-check took {:?}", started.elapsed());
        // Remembered: a second check does not run the probes.
        self_check(&node, &pi_root, &root.join("work"), &cache).unwrap();
        // The scratch folders are gone.
        assert_eq!(std::fs::read_dir(root.join("work")).unwrap().count(), 0);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
