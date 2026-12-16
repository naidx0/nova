import { useEffect, useRef, useState } from "react";
import { compressSteps, isSkillSlug, MAX_TEACH_STEPS, projectRuleFromSkill, redactText, stepInstruction, synthesizeSkillMarkdown, type TeachStep } from "./teach_trace";

type Edit = "assertion" | "counterexample" | number;
type ThreadFolder = { project?: string | null; worktree?: { path: string } | null };

export function teachRuleDestination(thread?: string, project?: string, row?: ThreadFolder) {
  if (thread) {
    const path = row?.worktree?.path ?? row?.project;
    return path ? { path, scope: { thread } } : undefined;
  }
  return project ? { path: project, scope: { project } } : undefined;
}

export default function TeachPanel({ view, active, project, thread }: { view: string; active: boolean; project?: string; thread?: string }) {
  const session = useRef<string>(undefined);
  const [recording, setRecording] = useState(false);
  const [pending, setPending] = useState(false);
  const [steps, setSteps] = useState<TeachStep[]>([]);
  const [edit, setEdit] = useState<Edit>();
  const [name, setName] = useState("");
  const [description, setDescription] = useState("");
  const [saving, setSaving] = useState(false);
  const [status, setStatus] = useState("");
  const [threadFolder, setThreadFolder] = useState<{ thread: string; row?: ThreadFolder }>();
  const destination = teachRuleDestination(thread, project, threadFolder?.thread === thread ? threadFolder?.row : undefined);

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
      if (topic === "teach.step" && id === session.current && typeof id === "string" && step) append(step as TeachStep);
    });
    return () => {
      off();
      const id = session.current;
      session.current = undefined;
      if (id) void window.nova.teachControl(view, id, "cancel").catch(() => {});
    };
  }, [active, view]);

  function append(step: TeachStep) {
    setSteps((current) => compressSteps([...current, step]).slice(0, MAX_TEACH_STEPS));
  }

  async function toggle() {
    setStatus("");
    setPending(true);
    const current = session.current;
    const id = current ?? crypto.randomUUID();
    session.current = id;
    try {
      await window.nova.teachControl(view, id, current ? "stop" : "start");
      if (session.current !== id) return;
      if (current) session.current = undefined;
      setRecording(!current);
    } catch (error) {
      if (session.current === id) {
        session.current = undefined;
        setRecording(false);
        setStatus(String(error));
      }
    } finally {
      setPending(false);
    }
  }

  const slugOk = isSkillSlug(name);
  const markdown = slugOk && description.trim() && steps.length
    ? synthesizeSkillMarkdown({ name, description, steps }) : "";
  const tooLarge = new TextEncoder().encode(markdown).length > 64 * 1024;
  const canSave = !!markdown && !tooLarge && !recording && !pending && !saving;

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

  return (
    <section className="teachPanel" aria-label="Teach browser flow" hidden={!active}>
      <div className="teachActions">
        <button type="button" onClick={toggle} disabled={pending || steps.length >= MAX_TEACH_STEPS && !recording}>
          {recording ? "Stop recording" : "Start recording"}
        </button>
        <button type="button" onClick={() => setEdit("assertion")} disabled={steps.length >= MAX_TEACH_STEPS}>Add assertion</button>
        <button type="button" onClick={() => setEdit("counterexample")} disabled={steps.length >= MAX_TEACH_STEPS}>Counterexample</button>
        <button type="button" disabled={!steps.length || recording || pending} onClick={() => { setSteps([]); setEdit(undefined); setStatus(""); }}>
          Clear trace
        </button>
      </div>
      {recording && <p className="teachHint" role="status">Recording in this Browser tab</p>}
      {steps.length === MAX_TEACH_STEPS && <p className="teachHint">The trace holds up to 200 steps.</p>}
      {steps.length ? (
        <ol className="teachTrace" aria-label="Recorded steps">
          {steps.map((step, index) => (
            <li key={index}>
              <span>{stepInstruction(step).replace(/`+\s?|\s?`+/g, "")}</span>
              <button type="button" aria-label={"Edit label for step " + (index + 1)} onClick={() => setEdit(index)}>Edit label</button>
            </li>
          ))}
        </ol>
      ) : <p className="teachHint">Record a flow in the Browser or show how to correct an agent’s mistake.</p>}
      {edit !== undefined && (
        <form className="teachForm" key={edit} onSubmit={(event) => {
          event.preventDefault();
          const form = new FormData(event.currentTarget);
          const text = redactText(String(form.get("text") ?? "").trim());
          if (edit === "assertion" && text) append({ kind: "assert_text", text });
          else if (edit === "counterexample" && text) append({
            kind: "counterexample", actual: text, expected: redactText(String(form.get("expected") ?? "").trim()),
          });
          else if (typeof edit === "number") setSteps((current) => current.map((step, i) => i === edit ? { ...step, label: text } : step));
          setEdit(undefined);
        }}>
          <label>
            {edit === "counterexample" ? "What went wrong" : edit === "assertion" ? "Expected page text" : "Step label"}
            <input name="text" required={typeof edit !== "number"} maxLength={600}
              defaultValue={typeof edit === "number" ? steps[edit]?.label : undefined} />
          </label>
          {edit === "counterexample" && (
            <label>What should happen instead<input name="expected" required maxLength={600} /></label>
          )}
          <div className="teachActions">
            <button type="submit">{typeof edit === "number" ? "Save label" : "Add to trace"}</button>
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
      </div>
      {status && <p className="teachHint" role="status">{status}</p>}
    </section>
  );
}
