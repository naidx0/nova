// The thread's Review tool: a second pair of eyes on its changes before they are merged (docs/CORE-API.md "Code
// review"). A reviewer the person picks reads the diff in a side thread of its own that only reads; its findings come
// back P1 first, each opening its file at the line in Files. Fix selected sends the chosen ones to the thread's own
// agent as one message. Loaded with its stylesheet the first time the tool opens.
import { useEffect, useMemo, useRef, useState } from "react";
import {
  label,
  reason,
  rpc,
  useQuery,
  localProviders,
  visibleProviders,
  type CodeReview,
  type DesktopRpc,
  type Panel,
  type Prefs,
  type Provider,
  type ReviewFinding,
  type Reviewer,
  type Severity,
} from "./api";
import { ChevronDown, CheckCircle, Ring, ScanSearch } from "./icons";
import { under, type Point } from "./menu";
import { notice } from "./message_base";
import { ModelPicker } from "./picker";
import { effortName, modelLabel, modelOf } from "./roster";

const ORDER: Severity[] = ["P1", "P2", "P3"];
const STATUS = { fixing: "Fix sent", fixed: "Fixed", dismissed: "Dismissed" } as const;
// What a finding's place reads as: the file and its line, or its lines.
export const place = (f: ReviewFinding) => f.file + ":" + f.start + (f.end > f.start ? "-" + f.end : "");
// A finding's file is from the repository's top; Files opens from the thread's folder, `within` it. Undefined: the
// file is outside that folder.
export const inFolder = (within: string, file: string) =>
  !within ? file : file.startsWith(within + "/") ? file.slice(within.length + 1) : undefined;
const active = (f: ReviewFinding) => f.status === "open" || f.status === "fixing";
const bySeverity = (a: ReviewFinding, b: ReviewFinding) =>
  ORDER.indexOf(a.severity) - ORDER.indexOf(b.severity) || a.file.localeCompare(b.file) || a.start - b.start;
// What is left to fix, P1 first, then what is fixed or set aside.
export function arrange(findings: ReviewFinding[]) {
  const sorted = [...findings].sort(bySeverity);
  return { left: sorted.filter(active), settled: sorted.filter((f) => !active(f)) };
}

// The reviewer as one short name: its model's, else its agent's.
function named(r: Reviewer | null | undefined, providers: Provider[]) {
  if (!r) return "No reviewer";
  const p = providers.find((x) => x.id === r.provider);
  return modelLabel(modelOf(p, r.model || undefined)) || r.model || p?.name || label(r.provider);
}

// What went wrong out of the panel's own lines: the background notice, one line, its title then the reason.
function failed(title: string, err: unknown) {
  notice.background("fail", [title, reason(err)].filter(Boolean).join(": "));
}

export function ReviewPanel({ thread, open, prefs, working }: {
  thread: string;
  open: (p: Panel) => void;
  prefs: Prefs;
  working?: boolean;
}) {
  const [offline, setOffline] = useState(false);
  const [rev, bump] = useState(0);
  useEffect(
    () => window.nova.listen(({ topic, payload }) => {
      if (topic === "offline") setOffline(true);
      if (topic === "review://changed" && payload?.thread === thread) bump((n) => n + 1);
    }),
    [thread],
  );
  const { data, error } = useQuery<CodeReview>("code_review", { thread }, rev);
  const models = useQuery<DesktopRpc["models"][1]>("models");
  const providers = useMemo(
    () => visibleProviders(localProviders(models.data, prefs), prefs.hidden).filter((p) => p.models.length && data?.reviewers.includes(p.id)),
    [models.data, prefs, data?.reviewers],
  );
  const [picked, pick] = useState<Reviewer & { effort?: string }>();
  const [picking, showPicker] = useState<Point>();
  const [chosen, choose] = useState<Set<string>>(new Set());
  const [starting, setStarting] = useState(false);
  const [busy, setBusy] = useState(false);
  const pickButton = useRef<HTMLButtonElement>(null);
  // A finding that is fixed or gone leaves the choice.
  useEffect(() => {
    if (!data) return;
    const can = new Set(data.findings.filter((f) => f.status !== "fixed").map((f) => f.id));
    choose((c) => (([...c].every((id) => can.has(id))) ? c : new Set([...c].filter((id) => can.has(id)))));
  }, [data]);

  const disconnected = <p className="reviewError" role="alert">Engine disconnected. Restart Nova to review changes.</p>;
  if (offline && !data) return disconnected;
  if (error && !data) return <p role="alert">{error}</p>;
  if (!data) return <small>Opening review...</small>;
  const preferred = picked || data.suggested;
  const visible = providers.find((p) => p.id === preferred?.provider);
  const provider = visible || providers[0];
  const reviewer: Reviewer | undefined = provider && (
    preferred?.model && modelOf(visible, preferred.model)
      ? preferred
      : { provider: provider.id, model: provider.models[0].id }
  );
  const running = starting || data.state === "running";
  const { left, settled } = arrange(data.findings);
  const findings = [...left, ...settled];
  const counts = ORDER.map((s) => [s, left.filter((f) => f.severity === s).length] as const).filter(([, n]) => n);
  const all = left.length > 0 && left.every((f) => chosen.has(f.id));

  async function act<T>(title: string, run: () => Promise<T>) {
    setBusy(true);
    try {
      return await run();
    } catch (err) {
      failed(title, err);
    } finally {
      setBusy(false);
      bump((n) => n + 1);
    }
  }
  const start = async () => {
    setStarting(true);
    try {
      await act("Could not start the review", () =>
        rpc("code_review.start", {
          thread,
          ...(reviewer && { provider: reviewer.provider }),
          ...(reviewer?.model && { model: reviewer.model }),
          ...(reviewer?.effort && { effort: reviewer.effort }),
        }));
    } finally {
      setStarting(false);
    }
  };
  const ids = () => findings.filter((f) => chosen.has(f.id)).map((f) => f.id);
  const fix = () =>
    act("Could not send the fixes", async () => {
      await rpc("code_review.fix", { thread, ids: ids() });
      choose(new Set());
    });
  const dismiss = () =>
    act("Could not dismiss", async () => {
      await rpc("code_review.dismiss", { thread, ids: ids() });
      choose(new Set());
    });
  const toggle = (id: string) =>
    choose((c) => {
      const next = new Set(c);
      if (!next.delete(id)) next.add(id);
      return next;
    });

  const current = modelOf(provider, reviewer?.model || undefined);
  const levels = current?.efforts || [];
  return (
    <div className="review">
      <div className="reviewHead">
        <b>Code review</b>
        {data.state !== "idle" && (
          <span className="reviewCount">
            {left.length} {left.length === 1 ? "finding" : "findings"}
          </span>
        )}
        {counts.map(([s, n]) => (
          <span key={s} className="sev" data-sev={s}>
            {s} {n}
          </span>
        ))}
      </div>
      {offline ? disconnected : (
        <div className="reviewBar">
          <button
            ref={pickButton}
            className="model"
            title="The agent and model that review"
            disabled={running || !providers.length}
            aria-expanded={!!picking}
            data-trigger
            onClick={() => showPicker(picking ? undefined : under(pickButton.current!))}
          >
            <b className="truncate">{named(reviewer, providers)}</b>
            {reviewer?.effort && levels.length > 0 && <span className="meLevel">{effortName(levels, reviewer.effort)}</span>}
            <ChevronDown />
          </button>
          <button className="sq row" disabled={running || working || busy || !reviewer} onClick={() => void start()}>
            <ScanSearch />
            {data.state === "idle" ? "Review changes" : "Review again"}
          </button>
        </div>
      )}
      {!offline && picking && (
        <ModelPicker
          at={picking}
          provider={provider}
          providers={providers}
          model={current}
          effort={reviewer?.effort || current?.recommended || levels[0] || ""}
          close={() => showPicker(undefined)}
          selectModel={(p, m, effort) => pick({ provider: p.id, model: m.id, effort })}
        />
      )}
      {data.scope && <p className="reviewScope">{data.scope}</p>}
      {!offline && running && (
        <div className="reviewState" role="status">
          <Ring />
          <span className="shimmer">Reviewing on {named(starting ? reviewer : data.reviewer, providers)}</span>
          <button
            className="sq row"
            disabled={busy && !starting}
            onClick={() => void act("Could not cancel the review", () => rpc("code_review.cancel", { thread }))}
          >
            Cancel
          </button>
        </div>
      )}
      {!running && data.state === "cancelled" && <p className="reviewEmpty" role="status">Review cancelled.</p>}
      {!running && data.state === "failed" && data.error && <p className="reviewError" role="alert">{data.error}</p>}
      {!offline && !reviewer && models.data && !running && (
        <p className="reviewEmpty">Show or add Claude Code or Codex in Settings to review changes.</p>
      )}
      {!offline && !running && data.state === "idle" && reviewer && (
        <p className="reviewEmpty">
          A reviewer reads this thread's changes and the files they touch, changes nothing, and lists what to fix
          before you merge.
        </p>
      )}
      {!running && data.state === "done" && !left.length && (
        <p className="reviewClean">
          <CheckCircle />
          Nothing left to fix.
        </p>
      )}
      <ul className="findings scroll" aria-label="Findings">
        {left.map((f) => (
          <Row key={f.id} f={f} chosen={chosen.has(f.id)} toggle={toggle} open={open} within={data.within} offline={offline} />
        ))}
        {settled.length > 0 && <li className="findingsDone">Fixed and dismissed</li>}
        {settled.map((f) => (
          <Row key={f.id} f={f} chosen={chosen.has(f.id)} toggle={toggle} open={open} within={data.within} offline={offline} />
        ))}
      </ul>
      {!offline && findings.length > 0 && (
        <div className="reviewFoot">
          <label className="selectAll">
            <input
              type="checkbox"
              checked={all}
              disabled={!left.length}
              onChange={() => choose(all ? new Set() : new Set(left.map((f) => f.id)))}
            />
            Select all
          </label>
          <button className="sq row" disabled={busy || !chosen.size} onClick={() => void dismiss()}>
            Dismiss
          </button>
          <button className="sq row solid" disabled={busy || running || working || !chosen.size} onClick={() => void fix()}>
            Fix selected{chosen.size ? " (" + chosen.size + ")" : ""}
          </button>
        </div>
      )}
    </div>
  );
}

export function Row({ f, chosen, toggle, open, within = "", offline }: {
  f: ReviewFinding;
  chosen: boolean;
  toggle: (id: string) => void;
  open: (p: Panel) => void;
  within?: string;
  offline?: boolean;
}) {
  const fixed = f.status === "fixed";
  const name = inFolder(within, f.file);
  return (
    <li className="finding" data-status={f.status}>
      <input
        type="checkbox"
        checked={chosen}
        disabled={fixed || offline}
        aria-label={"Choose " + f.title}
        onChange={() => toggle(f.id)}
      />
      <span className="sev" data-sev={f.severity}>
        {f.severity}
      </span>
      <div className="findingText">
        <b>{f.title}</b>
        <p>{f.why}</p>
        {offline || name === undefined ? (
          <span className="findingPlace">{place(f)}</span>
        ) : (
          <button
            className="findingPlace"
            title={"Open " + f.file + " at line " + f.start}
            onClick={() => open({ tool: "Files", name, line: f.start })}
          >
            {place(f)}
          </button>
        )}
        {f.fix && (
          <p className="findingFix">
            <b>Fix</b>
            {" " + f.fix}
          </p>
        )}
      </div>
      {f.status !== "open" && <span className="findingStatus">{STATUS[f.status]}</span>}
    </li>
  );
}
