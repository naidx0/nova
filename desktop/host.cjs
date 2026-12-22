// Discovery stays in Electron's main process. The renderer only sees desktop RPCs.
const { spawn } = require("node:child_process");
const { once, on } = require("node:events");
const { readFile } = require("node:fs/promises");
const { createConnection } = require("node:net");
const { join, resolve } = require("node:path");
const { setTimeout: delay } = require("node:timers/promises");
const WebSocket = require("ws");

function dataDir(env) {
  const home = process.platform === "win32" ? env.USERPROFILE || env.HOME : env.HOME || env.USERPROFILE;
  return resolve(env.SEQUENCE_DATA || (env.SEQUENCE_DEBUG_PROFILE
    ? join(env.SEQUENCE_DEBUG_PROFILE, "data") : join(home, ".sequence")));
}

// The profile file has no credential. The host supplies it only through an OS user-restricted channel. With `computer`,
// the key of another one, the socket is that computer's: paused, so its first word waits for whoever listens.
async function attach(env, cancellation, computer) {
  cancellation?.throwIfAborted();
  const data = dataDir(env);
  const { port, pid, host_generation, profile } = JSON.parse(await readFile(join(data, "host.json"), "utf8"));
  if (!Number.isInteger(port) || port < 1 || port > 65535 || !Number.isInteger(pid) || pid < 1 ||
      !/^[0-9a-f]{32}$/.test(host_generation) ||
      profile !== (env.SEQUENCE_DEBUG_PROFILE ? resolve(env.SEQUENCE_DEBUG_PROFILE) : null))
    throw Error("Invalid host descriptor");
  const path = process.platform === "win32" ? "\\\\.\\pipe\\nova-" + host_generation : join(data, "host.sock");
  const timeout = AbortSignal.timeout(2500);
  const signal = cancellation ? AbortSignal.any([cancellation, timeout]) : timeout;
  signal.throwIfAborted();
  const pipe = createConnection(path).setEncoding("utf8");
  let socket;
  try {
    let line = "";
    while (!line.includes("\n")) {
      const [bytes] = await once(pipe, "data", { signal });
      line += bytes.toString();
      if (line.length > 65536) throw Error("Invalid host response");
    }
    const identity = JSON.parse(line);
    if (identity.host_generation !== host_generation || identity.port !== port || identity.pid !== pid ||
        identity.profile !== profile || resolve(identity.data) !== data ||
        !/^[0-9a-f]{64}$/.test(identity.credential)) throw Error("Host changed");
    pipe.destroy();
    socket = new WebSocket("ws://127.0.0.1:" + port + (computer ? "/computer/" + computer : ""), {
      headers: { Authorization: "Bearer " + identity.credential }, perMessageDeflate: false,
    });
    if (computer) socket.once("open", () => socket.pause());
    await once(socket, "open", { signal });
    if (computer) return socket;
    const hello = await control(socket, "host.hello", signal);
    if (hello?.host_generation !== host_generation || hello?.pid !== pid) throw Error("Unexpected host");
    return socket;
  } catch (err) {
    socket?.on("error", () => {}).terminate();
    throw err;
  } finally {
    pipe.destroy();
  }
}

async function attachOrSpawn(binary, env, cancellation) {
  try {
    return await attach(env, cancellation);
  } catch {
    cancellation?.throwIfAborted();
  }
  // Only the store lock winner can replace a stale descriptor. Never kill a PID read from disk.
  const host = spawn(binary, ["--persist"], { env, windowsHide: true, detached: true, stdio: "ignore" });
  const exited = new AbortController();
  const signal = cancellation ? AbortSignal.any([cancellation, exited.signal]) : exited.signal;
  const onExit = (code, reason) => exited.abort(Error("Persistent host exited with " + (reason ?? code)));
  host.once("error", err => exited.abort(err));
  host.once("exit", onExit);
  host.unref();
  // Keychain approval can hold up publication indefinitely. Bound each handshake, not the live child's startup.
  try {
    while (true) {
      await delay(100, undefined, { signal });
      if (host.exitCode !== null || host.signalCode !== null) onExit(host.exitCode, host.signalCode);
      try {
        return await attach(env, signal);
      } catch {
        signal.throwIfAborted();
      }
    }
  } catch (err) {
    throw signal.reason ?? err;
  } finally {
    host.off("exit", onExit);
  }
}

async function control(socket, method, signal) {
  socket.send(JSON.stringify({ jsonrpc: "2.0", id: 0, method, params: {} }));
  for await (const [bytes] of on(socket, "message", { signal })) {
    const msg = JSON.parse(bytes);
    if (msg.method === "event") continue;
    if (msg.id !== 0 || msg.error) throw Error("Unexpected host reply");
    return msg.result;
  }
}

async function stop(env) {
  const socket = await attach(env);
  try {
    if (await control(socket, "host.stop", AbortSignal.timeout(5000)) !== true) throw Error("Host did not stop");
  } finally {
    socket.terminate();
  }
}
module.exports = { attach, attachOrSpawn, stop };
