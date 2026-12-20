// The thread's Review tool: a second pair of eyes on its changes before they are merged (docs/CORE-API.md "Code
// review"). It opens on a brief; a reviewer the person picks reads the diff in a session of its own that only reads,
// over a map of the changed files, a tile each as wide as its changed lines. Its findings come back Must fix first,
// each opening its file at the line in Files; a tile shows its own file's. Fix selected sends the chosen ones to the
// thread's own agent as one message. Loaded with its stylesheet the first time the tool opens.
import { useEffect, useMemo, useRef, useState } from "react";
import {
  label,
  reason,
  rpc,
  useQuery,
  localProviders,
  visibleProviders,
  type Change,
  type CodeReview,
  type DesktopRpc,
  type Panel,
  type Prefs,
  type Provider,
  type ReviewFinding,
  type Reviewer,
  type Severity,
} from "./api";
import { ChevronDown, CheckCircle, ProjectMark, Ring } from "./icons";
import { under, type Point } from "./menu";
import { notice } from "./message_base";
import { ModelPicker } from "./picker";
import { Bot, effortName, modelLabel, modelOf, pilotColour } from "./roster";

const ORDER: Severity[] = ["P1", "P2", "P3"];
// Severity is a word in its colour, never a chip: the review's P1, P2 and P3 as the person reads them.
export const SEVERITY: Record<Severity, string> = { P1: "Must fix", P2: "Worth a look", P3: "Note" };
const STATUS = { fixing: "Fix sent", fixed: "Fixed", dismissed: "Dismissed" } as const;
// The Pilot a review is drawn as: the Reviewer preset (bots.json roles), its mark and colour wherever it shows.
const REVIEWER = "reviewer";
// The most tiles the map draws; the rest are counted under it.
export const MAP_MAX = 48;
// What a finding's place reads as: the file and its line, or its lines.
export const place = (f: ReviewFinding) => f.file + ":" + f.start + (f.end > f.start ? "-" + f.end : "");
// A finding's file is from the repository's top; Files opens from the thread's folder, `within` it. Undefined: the
// file is outside that folder.
export const inFolder = (within: string, file: string) =>
  !within ? file : file.startsWith(within + "/") ? file.slice(within.length + 1) : undefined;
const active = (f: ReviewFinding) => f.status === "open" || f.status === "fixing";
const bySeverity = (a: ReviewFinding, b: ReviewFinding) =>
  ORDER.indexOf(a.severity) - ORDER.indexOf(b.severity) || a.file.localeCompare(b.file) || a.start - b.start;
// What is left to fix, Must fix first, then what is fixed or set aside.
export function arrange(findings: ReviewFinding[]) {
  const sorted = [...findings].sort(bySeverity);
  return { left: sorted.filter(active), settled: sorted.filter((f) => !active(f)) };
}

// Where the review stands for the person: the brief before the first one, reading while one runs, a stop that keeps
// what it had, the fix the thread's agent was sent, or done.
export type Phase = "brief" | "reading" | "stopped" | "fixing" | "done";
export function phaseOf(state: CodeReview["state"], findings: ReviewFinding[], starting = false): Phase {
  if (starting || state === "running") return "reading";
  if (state === "failed" || state === "cancelled") return "stopped";
  if (findings.some((f) => f.status === "fixing")) return "fixing";
  return state === "idle" ? "brief" : "done";
}

// The map's grain is progress: faint dots where nothing is read, a ripple where the reviewer reads now, a solid tint
// once read. The review streams no tool calls to the app, so while it runs the whole change ripples and once it is
// done all of it is read; a stop leaves it unread. While a fix runs, the files it was sent for ripple.
export type Grain = "unread" | "reading" | "read";
export function grainOf(phase: Phase, fixing: boolean, working = false): Grain {
  if (phase === "reading") return "reading";
  if (phase === "brief" || phase === "stopped") return "unread";
  return phase === "fixing" && fixing && working ? "reading" : "read";
}

// The changed files by folder, in the order the change lists them: each folder's files and its added and removed
// lines. A file's lines are at least one, so a binary file still has a tile.
export type Tile = { name: string; base: string; add: number; del: number; lines: number };
export type Folder = { dir: string; tiles: Tile[]; add: number; del: number };
export function folders(changes: Change[]): Folder[] {
  const out = new Map<string, Folder>();
  for (const c of changes) {
    const cut = c.name.lastIndexOf("/");
    const dir = c.name.slice(0, cut + 1);
    const add = c.add ?? 0,
      del = c.del ?? 0;
    let f = out.get(dir);
    if (!f) out.set(dir, (f = { dir, tiles: [], add: 0, del: 0 }));
    f.tiles.push({ name: c.name, base: c.name.slice(cut + 1), add, del, lines: Math.max(1, add + del) });
    f.add += add;
    f.del += del;
  }
  return [...out.values()];
}

// The findings a tile's file holds, from the thread's folder.
export const ofFile = (findings: ReviewFinding[], within: string, name: string) =>
  findings.filter((f) => inFolder(within, f.file) === name);

// Done is one sentence: what is left, by severity.
export function verdict(left: ReviewFinding[]) {
  const n = (s: Severity) => left.filter((f) => f.severity === s).length;
  const parts = [
    n("P1") && n("P1") + " must fix",
    n("P2") && n("P2") + " worth a look",
    n("P3") && n("P3") + (n("P3") === 1 ? " note" : " notes"),
  ].filter(Boolean);
  return parts.length ? parts.join(", ") + "." : "Nothing left to fix.";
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

const plural = (n: number, one: string, many = one + "s") => n + " " + (n === 1 ? one : many);
const MINUS = "\u2212";

// Where the change lives: its project's name and mark, and the branch, shown once over the map.
export type ReviewProject = { name: string; branch: string; mark?: { pattern: string; tone: string } };

export function ReviewPanel({ thread, open, prefs, working, changes = [], project }: {
  thread: string;
  open: (p: Panel) => void;
  prefs: Prefs;
  working?: boolean;
  changes?: Change[];
  project?: ReviewProject;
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
  // The file whose tile was pressed: the findings show only its own until it is pressed again.
  const [focus, setFocus] = useState<string>();
  // The file a finding under the pointer or in focus is in: its tile is marked.
  const [hot, setHot] = useState<string>();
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
  const phase = phaseOf(data.state, data.findings, starting);
  const within = data.within || "";
  const { left, settled } = arrange(data.findings);
  // A pressed tile whose file left the change no longer narrows anything.
  const only = focus && changes.some((c) => c.name === focus) ? focus : undefined;
  const mine = (f: ReviewFinding) => !only || inFolder(within, f.file) === only;
  const shownLeft = left.filter(mine);
  const shownSettled = settled.filter(mine);
  const findings = [...left, ...settled];
  const all = shownLeft.length > 0 && shownLeft.every((f) => chosen.has(f.id));
  const mustFix = left.filter((f) => f.severity === "P1" && f.status === "open");
  const fixing = left.filter((f) => f.status === "fixing");
  const add = changes.reduce((n, c) => n + (c.add ?? 0), 0),
    del = changes.reduce((n, c) => n + (c.del ?? 0), 0);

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
  const send = (ids: string[]) =>
    act("Could not send the fixes", async () => {
      await rpc("code_review.fix", { thread, ids });
      choose(new Set());
    });
  const ids = () => findings.filter((f) => chosen.has(f.id)).map((f) => f.id);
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
  const cannot = running || working || busy || !reviewer;
  // One solid action on the panel: what is chosen once something is, else the one next step of the phase.
  const solid = (on: boolean) => "sq" + (on && !chosen.size ? " solid" : "");
  const picker = (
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
  );
  const again = (on: boolean) => (
    <button className={solid(on)} disabled={cannot} onClick={() => void start()}>
      {phase === "stopped" ? "Retry" : "Review again"}
    </button>
  );
  const noReviewer = !reviewer && models.data && !running && (
    <p className="reviewEmpty">Show or add Claude Code or Codex in Settings to review changes.</p>
  );

  return (
    <div className={"review " + pilotColour(REVIEWER)} data-phase={phase}>
      <div className="reviewHead">
        <b>Code review</b>
        {phase === "brief" && <span className="reviewCount">Not started</span>}
        {phase === "stopped" && (
          <span className="reviewWord" data-state={data.state}>{data.state === "failed" ? "Stopped" : "Cancelled"}</span>
        )}
        {phase !== "brief" && findings.length > 0 && (
          <span className="reviewCount">{plural(left.length, "finding")}</span>
        )}
      </div>
      <div className="reviewBody scroll">
        {phase === "brief" && (
          <section className={offline ? "reviewBrief" : "reviewBrief reviewBar"}>
            <div className="briefLead">
              <Bot id={REVIEWER} state="idle" size={32} />
              <div>
                <b>Reviewer reads this change and lists what to fix.</b>
                <p>It changes nothing until you say so.</p>
              </div>
            </div>
            <dl className="briefFacts">
              <dt>Scope</dt>
              <dd>
                {project?.branch && <span className="mono truncate">{project.branch}</span>}
                {changes.length > 0 && (
                  <span className="briefNum">
                    {plural(changes.length, "file")} <span className="green">+{add}</span> <span className="red">{MINUS + del}</span>
                  </span>
                )}
              </dd>
              <dt>Checks</dt>
              <dd>Bugs, security, edge cases and tests</dd>
              <dt>Pilot</dt>
              <dd>
                <Bot id={REVIEWER} state="idle" size={16} />
                Reviewer
                {!offline && <span className="briefOn">on</span>}
                {!offline && picker}
              </dd>
              <dt>Time</dt>
              <dd>Up to 10 min, while you keep working</dd>
            </dl>
            {offline ? disconnected : (
              <div className="briefActs">
                <button className="sq solid" disabled={cannot} onClick={() => void start()}>
                  Start review
                </button>
              </div>
            )}
            {!offline && noReviewer}
          </section>
        )}
        {phase === "reading" && !offline && (
          <>
            <div className="reviewState" role="status">
              <Bot id={REVIEWER} state="working" size={28} />
              <div className="runText">
                <span className="runWho">
                  <b>Reviewer</b>
                  <span className="mono truncate">{named(starting ? reviewer : data.reviewer, providers)}</span>
                </span>
                <span className="liveLine">
                  <Ring />
                  <span className="shimmer">
                    {changes.length ? "Reading " + plural(changes.length, "changed file") : "Reading the change"}
                  </span>
                </span>
              </div>
              <button
                className="sq row"
                disabled={busy && !starting}
                onClick={() => void act("Could not cancel the review", () => rpc("code_review.cancel", { thread }))}
              >
                Cancel
              </button>
            </div>
            <p className="reviewNote">Its findings come back together when it finishes. Earlier ones stand until then.</p>
          </>
        )}
        {phase === "done" && (
          <section className="reviewVerdict">
            <Bot id={REVIEWER} state="idle" size={32} />
            <div>
              {left.length ? (
                <p className="reviewSay">{verdict(left)}</p>
              ) : (
                <p className="reviewSay reviewClean">
                  <CheckCircle />
                  Nothing left to fix.
                </p>
              )}
              <p className="reviewNote">Read on {named(data.reviewer, providers)}. It changed nothing.</p>
            </div>
          </section>
        )}
        {phase === "stopped" && (
          <section className="reviewVerdict" data-stop>
            <div>
              <p className="reviewSay">
                {data.state === "failed" ? "The review stopped." : "You cancelled the review."}
              </p>
              {data.state === "failed" && data.error && <p className="reviewError" role="alert">{data.error}</p>}
              <p className="reviewNote">
                {findings.length ? "Every finding so far is kept." : "Nothing was changed."}
              </p>
            </div>
          </section>
        )}
        {phase === "fixing" && (
          <section className="reviewFixing" role="status">
            <span className="liveLine">
              {working ? <Ring /> : <CheckCircle />}
              <span className={working ? "shimmer" : undefined}>
                {working
                  ? "The thread is fixing " + plural(fixing.length, "finding")
                  : "Sent " + plural(fixing.length, "finding") + " to the thread"}
              </span>
            </span>
            <ol className="reviewSteps">
              {fixing.map((f) => (
                <li key={f.id}>
                  <i className="stepMark" data-sev={f.severity} />
                  <span className="truncate">{f.title}</span>
                  <span className="findingPlace">{place(f)}</span>
                </li>
              ))}
            </ol>
            {!working && <p className="reviewNote">Review again to check them.</p>}
          </section>
        )}
        {phase !== "brief" && phase !== "reading" && (offline ? disconnected : (
          <div className="reviewBar">
            {phase === "done" && mustFix.length > 0 && (
              <button className={solid(true)} disabled={cannot} onClick={() => void send(mustFix.map((f) => f.id))}>
                {mustFix.length === 1 ? "Fix the must-fix" : "Fix the " + mustFix.length + " must-fix"}
              </button>
            )}
            {again(phase === "stopped" || (phase === "fixing" && !working))}
            {picker}
          </div>
        ))}
        {phase !== "brief" && !offline && noReviewer}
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
        {(changes.length > 0 || data.scope) && (
          <section className="reviewMapBox">
            <div className="mapHead">
              {project && (
                <span className="mapProject">
                  {project.mark && <ProjectMark {...project.mark} />}
                  <b className="truncate">{project.name}</b>
                  <span className="mono truncate">{project.branch}</span>
                </span>
              )}
              {data.scope ? <span className="reviewScope">{data.scope}</span> : <span className="mapCap">Width is lines changed</span>}
            </div>
            {changes.length > 0 && (
              <ReviewMap
                changes={changes}
                findings={left}
                within={within}
                phase={phase}
                working={working}
                focus={only}
                hot={hot}
                pick={(name) => setFocus(only === name ? undefined : name)}
                offline={offline}
              />
            )}
          </section>
        )}
        {only && (
          <div className="reviewFilter">
            <span className="mono truncate">{only}</span>
            <span>{shownLeft.length + shownSettled.length ? plural(shownLeft.length + shownSettled.length, "finding") : "Nothing found here"}</span>
            <button className="sq row" onClick={() => setFocus(undefined)}>Show all</button>
          </div>
        )}
        <ul className="findings" aria-label="Findings">
          {shownLeft.map((f) => (
            <Row key={f.id} f={f} chosen={chosen.has(f.id)} toggle={toggle} open={open} within={within} offline={offline} hot={setHot} />
          ))}
          {shownSettled.length > 0 && <li className="findingsDone">Fixed and dismissed</li>}
          {shownSettled.map((f) => (
            <Row key={f.id} f={f} chosen={chosen.has(f.id)} toggle={toggle} open={open} within={within} offline={offline} hot={setHot} />
          ))}
        </ul>
      </div>
      {!offline && findings.length > 0 && (
        <div className="reviewFoot">
          <label className="selectAll">
            <input
              type="checkbox"
              checked={all}
              disabled={!shownLeft.length}
              onChange={() => choose(all ? new Set() : new Set(shownLeft.map((f) => f.id)))}
            />
            Select all
          </label>
          <button className="sq row" disabled={busy || !chosen.size} onClick={() => void dismiss()}>
            Dismiss
          </button>
          <button className={"sq row" + (chosen.size ? " solid" : "")} disabled={busy || running || working || !chosen.size} onClick={() => void send(ids())}>
            Fix selected{chosen.size ? " (" + chosen.size + ")" : ""}
          </button>
        </div>
      )}
    </div>
  );
}

// The change as a map: a tile per changed file, grouped by folder, each as wide as its changed lines on one scale and
// inked with its added share over its removed share. A tile's grain says how far the review has read it, a mark on
// its lower edge stands for each finding left in it, and pressing it shows that file's findings.
export function ReviewMap({ changes, findings, within, phase, working, focus, hot, pick, offline }: {
  changes: Change[];
  findings: ReviewFinding[];
  within: string;
  phase: Phase;
  working?: boolean;
  focus?: string;
  hot?: string;
  pick: (name: string) => void;
  offline?: boolean;
}) {
  const groups = folders(changes.slice(0, MAP_MAX));
  const tiles = groups.flatMap((g) => g.tiles);
  const total = tiles.reduce((n, t) => n + t.lines, 0);
  const more = changes.length - tiles.length;
  return (
    <div
      className="reviewMap"
      style={{ ["--total" as string]: total, ["--rows" as string]: Math.min(3, Math.ceil(tiles.length / 6)) }}
    >
      {groups.map((g) => (
        <div key={g.dir} className="mapDir">
          <div className="dirLabel">
            <span className="dirName mono">{g.dir || "./"}</span>
            <span className="dirNum mono">
              <span className="green">+{g.add}</span> <span className="red">{MINUS + g.del}</span>
            </span>
          </div>
          <div className="mapTiles">
            {g.tiles.map((t) => {
              const found = ofFile(findings, within, t.name);
              const grain = grainOf(phase, found.some((f) => f.status === "fixing"), working);
              const says = t.name + "  +" + t.add + " " + MINUS + t.del + (found.length ? ", " + plural(found.length, "finding") : "");
              return (
                <button
                  key={t.name}
                  className="mapTile"
                  data-grain={grain}
                  data-hot={hot === t.name || undefined}
                  aria-pressed={focus === t.name}
                  aria-label={says}
                  title={says}
                  disabled={offline}
                  style={{ ["--n" as string]: t.lines, ["--a" as string]: (t.lines > 1 || t.add ? t.add / Math.max(1, t.add + t.del) : 0.5).toFixed(3) }}
                  onClick={() => pick(t.name)}
                >
                  <span className="tileFace">
                    <i className="tileRead" />
                  </span>
                  <span className="tileName">{t.base}</span>
                  {found.slice(0, 5).map((f, i) => (
                    <i key={f.id} className="tileMark" data-sev={f.severity} style={{ ["--i" as string]: i }} />
                  ))}
                </button>
              );
            })}
          </div>
        </div>
      ))}
      {more > 0 && <p className="mapMore">And {plural(more, "more file")}</p>}
    </div>
  );
}

export function Row({ f, chosen, toggle, open, within = "", offline, hot }: {
  f: ReviewFinding;
  chosen: boolean;
  toggle: (id: string) => void;
  open: (p: Panel) => void;
  within?: string;
  offline?: boolean;
  hot?: (file?: string) => void;
}) {
  const fixed = f.status === "fixed";
  const name = inFolder(within, f.file);
  const mark = hot && name !== undefined ? () => hot(name) : undefined;
  const unmark = hot && (() => hot(undefined));
  return (
    <li className="finding" data-status={f.status} onMouseEnter={mark} onMouseLeave={unmark} onFocus={mark} onBlur={unmark}>
      <input
        type="checkbox"
        checked={chosen}
        disabled={fixed || offline}
        aria-label={"Choose " + f.title}
        onChange={() => toggle(f.id)}
      />
      <span className="sev" data-sev={f.severity}>
        {SEVERITY[f.severity]}
      </span>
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
      {f.status !== "open" ? <span className="findingStatus">{STATUS[f.status]}</span> : <span />}
      <div className="findingText">
        <b>{f.title}</b>
        <p>{f.why}</p>
        {f.fix && (
          <p className="findingFix">
            <b>Fix</b>
            {" " + f.fix}
          </p>
        )}
      </div>
    </li>
  );
}
