import { useLayoutEffect, useState } from "react";
import { connect, label, reason, type ConnectPing } from "./api";
// Loaded only from pages, so this import adds nothing to the launch chunk.
import { rungName } from "./pages";
import { Activity, Copy } from "./icons";
import { copyText } from "./artifact_actions";

/** Ask about one computer. A call that fails before the engine answers is still a report the person reads. */
export async function testConnection(key: string): Promise<ConnectPing> {
  try {
    return await connect.ping(key);
  } catch (e) {
    return {
      reachable: false, transport: null, rtt_ms: null, os: null, version: null, providers: [],
      problem: reason(e), hint: "Check this computer is signed in to Nova Connect, then test again.",
    };
  }
}

/** One card's tests, in order: a newer test, or `drop` when the card's computer changes or loses admission, discards
 * what an older test would still show. */
export function tester(show: (report: ConnectPing | undefined) => void, busy: (on: boolean) => void) {
  let current = 0;
  return {
    async run(key: string) {
      const mine = ++current;
      show(undefined);
      busy(true);
      const report = await testConnection(key);
      if (mine !== current) return;
      show(report);
      busy(false);
    },
    drop() {
      current++;
      show(undefined);
      busy(false);
    },
  };
}

/** The computer a report is about, as its row shows it. */
export type About = { name: string; word: string; reason: string };

const path = (r: ConnectPing) => !r.transport ? "Unknown" : r.transport === "mailbox" ? "No live link" : rungName(r.transport);

/** The plain text Copy diagnostics puts on the clipboard, for a message or an issue. */
export function diagnostics(about: About, r: ConnectPing) {
  return [
    "Computer: " + about.name,
    "State: " + about.word,
    about.reason && "Reason: " + about.reason,
    "Reachable: " + (r.reachable ? "yes" : "no"),
    "Path: " + path(r),
    r.rtt_ms != null && "Round trip: " + r.rtt_ms + " ms",
    // Error text, hints and arbitrary peer strings stay off the clipboard.
    r.version && /^v?\d+\.\d+\.\d+$/.test(r.version) && "Version: " + r.version,
    r.os && ["macos", "windows", "linux"].includes(r.os) && "OS: " + r.os,
    r.reachable && "Agent CLIs: " + r.providers.length,
  ].filter(Boolean).join("\n");
}

export function PingReport({ report, about }: { report: ConnectPing; about?: About }) {
  const [copied, setCopied] = useState(false);
  return <>
    <div className="connectStats" role="status">
      <span className={report.reachable ? "machineState green" : "machineState red"}>
        {report.reachable ? "Reachable" : "Unreachable"}</span>
      {report.transport && <span>Path <b>{report.transport === "mailbox"
        ? "No live link" : rungName(report.transport)}</b></span>}
      {report.rtt_ms != null && <span>Round trip <b>{report.rtt_ms} ms</b></span>}
      {report.reachable && <span>Agent CLIs <b>{report.providers.length
        ? report.providers.map(label).join(", ") : "None"}</b></span>}
    </div>
    {report.problem && <p><span className="red">{report.problem}</span></p>}
    {report.hint && <p>{report.hint}</p>}
    {about && <div className="connectActions">
      <button className="pill" onClick={() => void copyText(diagnostics(about, report)).then(setCopied)}>
        <Copy />
        {copied ? "Copied" : "Copy diagnostics"}
      </button>
    </div>}
  </>;
}

export function TestConnection({ machine, about }: { machine: string; about?: About }) {
  const [report, show] = useState<ConnectPing>();
  const [busy, setBusy] = useState(false);
  const [test] = useState(() => tester(show, setBusy));
  // Discard both completed and in-flight tests before painting a changed row.
  useLayoutEffect(() => () => test.drop(), [machine, about?.name, about?.word, about?.reason, test]);
  return <>
    <div className="connectActions">
      <button className="pill" disabled={busy} onClick={() => test.run(machine)}>
        <Activity />
        {busy ? "Testing…" : "Test connection"}
      </button>
    </div>
    {report && <PingReport report={report} about={about} />}
  </>;
}
