import { useEffect, useReducer, useRef, useState } from "react";
import {
  compressSteps,
  isSkillSlug,
  MAX_TEACH_STEPS,
  moveStep,
  projectRuleFromSkill,
  redactText,
  removeStep,
  setStepAvoid,
  stepSummary,
  synthesizeSkillMarkdown,
  type StepAvoid,
  type TeachStep,
} from "./teach_trace";

type Edit =
  | { kind: "assertion" }
  | { kind: "counterexample" }
  | { kind: "label"; index: number }
  | { kind: "avoid"; index: number };
type ThreadFolder = { project?: string | null; worktree?: { path: string } | null };

export type TeachTraceState = {
  steps: TeachStep[];
  undo?: { steps: TeachStep[]; label: string };
};

export type TeachTraceAction =
  | { type: "append"; step: TeachStep }
  | { type: "move"; index: number; delta: number }
  | { type: "remove"; index: number }
  | { type: "label"; index: number; label: string }
  | { type: "avoid"; index: number; avoid?: StepAvoid }
  | { type: "clear" }
  | { type: "undo" };

export function teachTraceReducer(state: TeachTraceState, action: TeachTraceAction): TeachTraceState {
  switch (action.type) {
    case "append": {
      const tail = state.steps.length
        ? compressSteps([state.steps[state.steps.length - 1], action.step])
        : compressSteps([action.step]);
      return { steps: [...state.steps.slice(0, -1), ...tail].slice(0, MAX_TEACH_STEPS) };
    }
    case "move": {
      const target = action.index + action.delta;
      if (!Number.isInteger(action.index) || !Number.isInteger(action.delta) || action.delta === 0
        || action.index < 0 || action.index >= state.steps.length || target < 0 || target >= state.steps.length) {
        return state;
      }
      return {
        steps: moveStep(state.steps, action.index, action.delta),
        undo: { steps: state.steps, label: "Moved step " + (action.index + 1) + (action.delta < 0 ? " up" : " down") },
      };
    }
    case "remove": {
      if (!Number.isInteger(action.index) || action.index < 0 || action.index >= state.steps.length) return state;
      return {
        steps: removeStep(state.steps, action.index),
        undo: { steps: state.steps, label: "Deleted step " + (action.index + 1) },
      };
    }
    case "label": {
      if (!Number.isInteger(action.index) || action.index < 0 || action.index >= state.steps.length) return state;
      const text = redactText(action.label.trim());
      return {
        steps: state.steps.map((step, i) => {
          if (i !== action.index) return step;
          if (!text) {
            const { label: _dropped, ...rest } = step;
            return rest;
          }
          return { ...step, label: text };
        }),
      };
    }
    case "avoid": {
      if (!Number.isInteger(action.index) || action.index < 0 || action.index >= state.steps.length) return state;
      return { steps: setStepAvoid(state.steps, action.index, action.avoid) };
    }
    case "clear":
      return state.steps.length ? { steps: [], undo: { steps: state.steps, label: "Cleared trace" } } : state;
    case "undo":
      return state.undo ? { steps: state.undo.steps } : state;
  }
}

export async function copyTeachMarkdown(
  markdown: string,
  clipboard: Pick<Clipboard, "writeText"> | undefined = globalThis.navigator?.clipboard,
): Promise<{ ok: true } | { ok: false; error: string }> {
  if (!markdown) return { ok: false, error: "Nothing to copy yet." };
  if (!clipboard?.writeText) return { ok: false, error: "Clipboard is unavailable." };
  try {
    await clipboard.writeText(markdown);
    return { ok: true };
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    return { ok: false, error: message || "Could not copy Markdown." };
  }
}

export function teachRuleDestination(thread?: string, project?: string, row?: ThreadFolder) {
  if (thread) {
    const path = row?.worktree?.path ?? row?.project;
    return path ? { path, scope: { thread } } : undefined;
  }
  return project ? { path: project, scope: { project } } : undefined;
}

export function TeachUndoBar({ label, onUndo }: { label: string; onUndo: () => void }) {
  return (
    <div className="teachUndo">
      <span>{label}.</span>
      <button type="button" onClick={onUndo}>Undo</button>
    </div>
  );
}

export function TeachTraceList({ steps, onMove, onRemove, onEditLabel, onEditAvoid }: {
  steps: readonly TeachStep[];
  onMove: (index: number, delta: number) => void;
  onRemove: (index: number) => void;
  onEditLabel: (index: number) => void;
  onEditAvoid: (index: number) => void;
}) {
  return (
    <ol className="teachTrace" aria-label="Recorded steps">
      {steps.map((step, index) => (
        <li key={index} className={step.avoid ? "teachStepAvoid" : undefined}>
          <span>{stepSummary(step)}</span>
          <span className="teachStepControls">
            <button type="button" aria-label={"Move step " + (index + 1) + " up"} title="Move up"
              disabled={index === 0} onClick={() => onMove(index, -1)}>Up</button>
            <button type="button" aria-label={"Move step " + (index + 1) + " down"} title="Move down"
              disabled={index === steps.length - 1} onClick={() => onMove(index, 1)}>Down</button>
            <button type="button" aria-label={"Edit label for step " + (index + 1)}
              onClick={() => onEditLabel(index)}>Edit label</button>
            {step.kind !== "counterexample" && (
              <button type="button" className={step.avoid ? "teachAvoidActive" : undefined}
                aria-pressed={Boolean(step.avoid)}
                aria-label={(step.avoid ? "Edit avoid note for step " : "Mark step ") + (index + 1) + (step.avoid ? "" : " as avoid")}
                onClick={() => onEditAvoid(index)}>
                {step.avoid ? "Avoided" : "Avoid"}
              </button>
            )}
            <button type="button" aria-label={"Delete step " + (index + 1)} title="Delete step"
              onClick={() => onRemove(index)}>Delete</button>
          </span>
          {step.avoid && (
            <span className="teachAvoidNote">
              Do not do this{step.avoid.instead ? " — instead: " + step.avoid.instead : ""}
            </span>
          )}
        </li>
      ))}
    </ol>
  );
}

export default function TeachPanel({ view, active, project, thread }: { view: string; active: boolean; project?: string; thread?: string }) {
  const session = useRef<string>(undefined);
  const copyTimer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const [recording, setRecording] = useState(false);
  const [pending, setPending] = useState(false);
  const [trace, dispatch] = useReducer(teachTraceReducer, { steps: [] });
  const { steps, undo } = trace;
  const [edit, setEdit] = useState<Edit>();
  const [name, setName] = useState("");
  const [description, setDescription] = useState("");
  const [saving, setSaving] = useState(false);
  const [copied, setCopied] = useState(false);
  const [status, setStatus] = useState("");
  const [threadFolder, setThreadFolder] = useState<{ thread: string; row?: ThreadFolder }>();
  const destination = teachRuleDestination(thread, project, threadFolder?.thread === thread ? threadFolder?.row : undefined);

  useEffect(() => () => clearTimeout(copyTimer.current), []);

  useEffect(() => {
    if (!active || !thread) return;
    let live = true;
    window.nova.call<{ row?: ThreadFolder }>("thread", { thread }).then(
      ({ row }) => { if (live) setThreadFolder({ thread, row }); },
      () => { if (live) setThreadFolder(undefined); },
    );
    return () => { live = false; };
  }, [active, thread]);

  useEffect(() => {
    if (!active) {
      setRecording(false);
      setPending(false);
      return;
    }
    const off = window.nova.listen(({ topic, id, step }) => {
      if (typeof id !== "string" || id !== session.current) return;
      if (topic === "teach.step" && step) {
        dispatch({ type: "append", step: step as TeachStep });
      } else if (topic === "teach.stopped") {
        session.current = undefined;
        setRecording(false);
        setPending(false);
      }
    });
    return () => {
      off();
      const id = session.current;
      session.current = undefined;
      if (id) void window.nova.teachControl(view, id, "cancel").catch(() => {});
    };
  }, [active, view]);

  async function toggle() {
    setStatus("");
    setPending(true);
    const current = session.current;
    const id = current ?? crypto.randomUUID();
    session.current = id;
    try {
      await window.nova.teachControl(view, id, current ? "stop" : "start");
      if (session.current !== id || current) return;
      setRecording(true);
      setPending(false);
    } catch (error) {
      if (session.current === id) {
        session.current = undefined;
        setRecording(false);
        setPending(false);
        setStatus(String(error));
      }
    }
  }

  const slugOk = isSkillSlug(name);
  const markdown = slugOk && description.trim() && steps.length
    ? synthesizeSkillMarkdown({ name, description, steps }) : "";
  const tooLarge = new TextEncoder().encode(markdown).length > 64 * 1024;
  const canCopy = !!markdown && !tooLarge && !recording && !pending;
  const canSave = canCopy && !saving;

  useEffect(() => { setCopied(false); }, [markdown]);

  async function save(rule: boolean) {
    if (!canSave || (rule && !destination)) return;
    setSaving(true);
    setStatus("");
    try {
      if (rule) {
        await window.nova.call("rules_save", { ...destination?.scope, path: "AGENTS.md", text: projectRuleFromSkill(markdown), append: true });
      } else {
        await window.nova.call("skill_save", { scope: "user", dir: name, text: markdown, create: true });
      }
      setStatus(rule ? "Saved to the project’s AGENTS.md." : "Saved " + name + "/SKILL.md to your skills.");
    } catch (error) {
      setStatus(String(error).split("Error: ").at(-1)!);
    } finally {
      setSaving(false);
    }
  }

  async function copyMarkdown() {
    if (!canCopy) return;
    setStatus("");
    const result = await copyTeachMarkdown(markdown);
    if (result.ok) {
      setCopied(true);
      clearTimeout(copyTimer.current);
      copyTimer.current = setTimeout(() => setCopied(false), 2000);
    } else {
      setCopied(false);
      setStatus(result.error);
    }
  }

  const editKey = edit ? ("index" in edit ? edit.kind + ":" + edit.index : edit.kind) : undefined;
  const editingStep = edit && "index" in edit ? steps[edit.index] : undefined;

  return (
    <section className="teachPanel" aria-label="Teach browser flow" hidden={!active}>
      <div className="teachActions">
        <button type="button" onClick={toggle} disabled={pending || steps.length >= MAX_TEACH_STEPS && !recording}>
          {recording ? "Stop recording" : "Start recording"}
        </button>
        <button type="button" onClick={() => setEdit({ kind: "assertion" })} disabled={steps.length >= MAX_TEACH_STEPS}>Add assertion</button>
        <button type="button" onClick={() => setEdit({ kind: "counterexample" })} disabled={steps.length >= MAX_TEACH_STEPS}>Counterexample</button>
        <button type="button" disabled={!steps.length || recording || pending} onClick={() => { dispatch({ type: "clear" }); setEdit(undefined); setStatus(""); }}>
          Clear trace
        </button>
      </div>
      {recording && <p className="teachHint" role="status">Recording in this Browser tab</p>}
      {steps.length === MAX_TEACH_STEPS && <p className="teachHint">The trace holds up to 200 steps.</p>}
      {undo && <TeachUndoBar label={undo.label} onUndo={() => { dispatch({ type: "undo" }); setEdit(undefined); }} />}
      {steps.length ? (
        <TeachTraceList
          steps={steps}
          onMove={(index, delta) => { dispatch({ type: "move", index, delta }); setEdit(undefined); }}
          onRemove={(index) => { dispatch({ type: "remove", index }); setEdit(undefined); }}
          onEditLabel={(index) => setEdit({ kind: "label", index })}
          onEditAvoid={(index) => setEdit({ kind: "avoid", index })}
        />
      ) : <p className="teachHint">Record a flow in the Browser or show how to correct an agent’s mistake.</p>}
      {edit && (
        <form className="teachForm" key={editKey} onSubmit={(event) => {
          event.preventDefault();
          const form = new FormData(event.currentTarget);
          if (edit.kind === "avoid") {
            const instead = String(form.get("instead") ?? "").trim();
            dispatch({ type: "avoid", index: edit.index, avoid: instead ? { instead } : {} });
          } else {
            const text = redactText(String(form.get("text") ?? "").trim());
            if (edit.kind === "assertion" && text) dispatch({ type: "append", step: { kind: "assert_text", text } });
            else if (edit.kind === "counterexample" && text) dispatch({
              type: "append",
              step: { kind: "counterexample", actual: text, expected: redactText(String(form.get("expected") ?? "").trim()) },
            });
            else if (edit.kind === "label") dispatch({ type: "label", index: edit.index, label: text });
          }
          setEdit(undefined);
        }}>
          {edit.kind === "avoid" ? (
            <label>
              Do not do this — what should happen instead (optional)
              <input name="instead" maxLength={600} defaultValue={editingStep?.avoid?.instead ?? ""}
                placeholder="Instead click Details" />
            </label>
          ) : (
            <label>
              {edit.kind === "counterexample" ? "What went wrong" : edit.kind === "assertion" ? "Expected page text" : "Step label"}
              <input name="text" required={edit.kind !== "label"} maxLength={600}
                defaultValue={edit.kind === "label" ? editingStep?.label : undefined} />
            </label>
          )}
          {edit.kind === "counterexample" && (
            <label>What should happen instead<input name="expected" required maxLength={600} /></label>
          )}
          <div className="teachActions">
            <button type="submit">
              {edit.kind === "label" ? "Save label" : edit.kind === "avoid" ? (editingStep?.avoid ? "Save avoid" : "Mark avoid") : "Add to trace"}
            </button>
            {edit.kind === "avoid" && editingStep?.avoid && (
              <button type="button" onClick={() => { dispatch({ type: "avoid", index: edit.index, avoid: undefined }); setEdit(undefined); }}>
                Remove avoid
              </button>
            )}
            <button type="button" onClick={() => setEdit(undefined)}>Cancel</button>
          </div>
        </form>
      )}
      <div className="teachForm">
        <label>
          Skill name
          <input value={name} onChange={(e) => setName(e.target.value)} maxLength={64}
            placeholder="check-an-order" autoComplete="off" aria-invalid={!!name && !slugOk} />
        </label>
        <label>
          When to use it
          <input value={description} onChange={(e) => setDescription(e.target.value)} maxLength={600} />
        </label>
      </div>
      {name && !slugOk && <p className="teachHint">Use lowercase letters, numbers and hyphens.</p>}
      {tooLarge && <p className="teachHint">The export exceeds 64 KiB.</p>}
      <details>
        <summary>Preview SKILL.md</summary>
        {markdown ? <pre>{markdown}</pre> : <p className="teachHint">Add a step, a name and when to use the skill.</p>}
      </details>
      <div className="teachActions">
        <button className="sq solid" type="button" disabled={!canSave} onClick={() => void save(false)}>Save skill</button>
        {destination && <button className="sq" type="button" title={destination.path} disabled={!canSave} onClick={() => void save(true)}>Save project rule</button>}
        <button className="sq" type="button" disabled={!canCopy} onClick={() => void copyMarkdown()}>{copied ? "Copied" : "Copy Markdown"}</button>
      </div>
      {status && <p className="teachHint" role="status">{status}</p>}
    </section>
  );
}
