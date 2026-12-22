// What a window calls over: a socket, and the calls that wait for their answer on it. Each window has one of its own
// (computers.cjs), so one computer's answer never reaches another's window. `event` and `link` hear the rest.
const WebSocket = require("ws");

const BACKLOG = 32 * 1024 * 1024;
function connection() {
  const pending = new Map();
  let serial = 0, socket;
  const line = {
    open(next) {
      socket = next;
      socket.on("message", (bytes) => {
        let msg;
        try {
          msg = JSON.parse(bytes.toString());
        } catch {
          return;
        }
        if (msg === null || typeof msg !== "object") return;
        if (msg.method === "event") return line.event?.(msg.params);
        if (msg.link) return line.link?.(msg.link);
        const call = pending.get(msg.id);
        if (!call) return;
        pending.delete(msg.id);
        if (msg.error) call.reject(Error(msg.error.message));
        else call.resolve(msg.result);
      });
    },
    request: (method, params) => new Promise((resolve, reject) => {
      if (socket.readyState !== WebSocket.OPEN) throw Error("Engine unavailable");
      if (socket.bufferedAmount > BACKLOG) throw Error("Nova is busy. Try again in a moment.");
      const id = ++serial;
      // Serialized before it is pending: params that cannot be sent leave nothing behind.
      const frame = JSON.stringify({ jsonrpc: "2.0", id, method, params });
      pending.set(id, { resolve, reject });
      socket.send(frame, (err) => {
        if (!err || !pending.delete(id)) return;
        reject(err);
      });
    }),
    /** End every call that waits. None is sent again. */
    drop(why) {
      const calls = [...pending.values()];
      pending.clear();
      for (const call of calls) call.reject(new Error(why));
    },
    end() {
      line.drop("Engine disconnected");
      socket?.terminate();
    },
  };
  return line;
}

module.exports = { connection };
