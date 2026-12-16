import { useEffect, useState } from "react";
import { connect, label, reason, type ConnectPing } from "./api";
// Loaded only from pages, so this import adds nothing to the launch chunk.
import { rungName } from "./pages";
import { Activity } from "./icons";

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

export function PingReport({ report }: { report: ConnectPing }) {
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
  </>;
}

export function TestConnection({ machine }: { machine: string }) {
  const [report, show] = useState<ConnectPing>();
  const [busy, setBusy] = useState(false);
  const [test] = useState(() => tester(show, setBusy));
  useEffect(() => () => test.drop(), [machine, test]);
  return <>
    <div className="connectActions">
      <button className="pill" disabled={busy} onClick={() => test.run(machine)}>
        <Activity />
        {busy ? "Testing…" : "Test connection"}
      </button>
    </div>
    {report && <PingReport report={report} />}
  </>;
}
