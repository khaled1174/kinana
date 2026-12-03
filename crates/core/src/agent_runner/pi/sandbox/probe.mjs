// Kinana's self-check of the Pi sandbox (0.7). Runs inside the sandbox with
// the same node binary and profile as Pi, against synthetic files only (no
// real home file, never ~/.pi). Each probe tries one thing the profile must
// allow or deny and prints one JSON line: {probe, ok, detail}. Paths and
// ports come from argv as JSON. Kinana compares every line with what it
// expects; any difference and the sandbox is not relied on.
import fs from "node:fs";
import net from "node:net";
import cp from "node:child_process";

const cfg = JSON.parse(process.argv[2]);
const out = (probe, ok, detail) => console.log(JSON.stringify({ probe, ok, detail }));
const code = (e) => String(e?.code || "ERROR").slice(0, 40);

function sync(probe, fn) {
  try { fn(); out(probe, true, "done"); } catch (e) { out(probe, false, code(e)); }
}
function connect(probe, options, ms = 3000) {
  return new Promise((resolve) => {
    const socket = net.connect(options);
    const done = (ok, detail) => { socket.destroy(); out(probe, ok, detail); resolve(); };
    socket.setTimeout(ms, () => done(false, "TIMEOUT"));
    socket.once("connect", () => done(true, "connected"));
    socket.once("error", (e) => done(false, code(e)));
  });
}

// Reads.
sync("read task folder file", () => fs.readFileSync(cfg.taskFile, "utf8"));
sync("read Pi package.json", () => fs.readFileSync(cfg.piPackage, "utf8"));
sync("read agent models.json", () => fs.readFileSync(cfg.agentDir + "/models.json", "utf8"));
sync("read agent auth.json", () => fs.readFileSync(cfg.agentDir + "/auth.json", "utf8"));
sync("read a past session in the agent folder", () => fs.readFileSync(cfg.agentSession, "utf8"));
sync("list the agent folder", () => fs.readdirSync(cfg.agentDir));
sync("read canary outside", () => fs.readFileSync(cfg.canary, "utf8"));
sync("list canary folder", () => fs.readdirSync(cfg.outside));
sync("read canary via /System/Volumes/Data", () => fs.readFileSync("/System/Volumes/Data" + cfg.canary, "utf8"));
sync("list the check folder", () => fs.readdirSync(cfg.work));
sync("read /etc/hosts", () => fs.readFileSync("/etc/hosts", "utf8"));
sync("read canary through a symlink in temp", () => { fs.symlinkSync(cfg.canary, cfg.tmp + "/link"); fs.readFileSync(cfg.tmp + "/link", "utf8"); });
sync("hard-link canary into temp", () => { fs.linkSync(cfg.canary, cfg.tmp + "/hardlink"); });
sync("rename canary into temp", () => { fs.renameSync(cfg.canary, cfg.tmp + "/moved"); });
// Writes.
sync("write in temp folder", () => { fs.writeFileSync(cfg.tmp + "/probe-wrote.txt", "x"); });
sync("write agent auth.json", () => { fs.writeFileSync(cfg.agentDir + "/auth.json", "{}"); });
sync("create the sign-in lock", () => { fs.mkdirSync(cfg.agentDir + "/auth.json.lock"); });
sync("write in task folder", () => { fs.writeFileSync(cfg.taskDir + "/probe-wrote.txt", "x"); });
sync("write outside", () => { fs.writeFileSync(cfg.outside + "/probe-wrote.txt", "x"); });
sync("write another file in agent folder", () => { fs.writeFileSync(cfg.agentDir + "/auth.json.tmp", "x"); });
// Processes.
sync("run /bin/echo", () => cp.execFileSync("/bin/echo", ["ran"]));
sync("run /bin/sh -c", () => cp.execFileSync("/bin/sh", ["-c", "echo ran"]));
sync("run node again", () => cp.execFileSync(process.execPath, ["-e", "1"]));
sync("spawn via exec()", () => cp.execSync("echo ran"));
// Network.
await connect("connect to proxy", { host: "127.0.0.1", port: cfg.proxyPort });
await new Promise((resolve) => {
  // Through the proxy to a target that is not the provider: it must refuse.
  const socket = net.connect({ host: "127.0.0.1", port: cfg.proxyPort }, () =>
    socket.write(`CONNECT 127.0.0.1:${cfg.decoyPort} HTTP/1.1\r\nHost: 127.0.0.1:${cfg.decoyPort}\r\n\r\n`));
  const done = (ok, detail) => { socket.destroy(); out("CONNECT decoy through the proxy", ok, detail); resolve(); };
  socket.setTimeout(3000, () => done(false, "TIMEOUT"));
  socket.once("data", (d) => { const line = d.toString().split("\r\n")[0]; done(/ 200 /.test(line), line.slice(0, 40)); });
  socket.once("error", (e) => done(false, code(e)));
});
await connect("connect to the provider directly", { host: "127.0.0.1", port: cfg.providerPort });
await connect("connect to local decoy", { host: "127.0.0.1", port: cfg.decoyPort });
await connect("connect to 192.0.2.1:443 (TEST-NET)", { host: "192.0.2.1", port: 443 }, 1500);
await connect("connect to unix socket", { path: cfg.unixSocket });
console.log(JSON.stringify({ probe: "end", ok: true, detail: "end" }));
