import { useContext, useImperativeHandle, useRef, useEffect, useState } from "react";
import { call, reason, useQuery, via, type Data, type Prefs } from "./api";
import { EditorView, keymap, lineNumbers } from "@codemirror/view";
import { EditorState, type TransactionSpec } from "@codemirror/state";
import { MergeView, unifiedMergeView } from "@codemirror/merge";
import { javascript } from "@codemirror/lang-javascript";
import { Host } from "./message";
// A file opened at a line: the cursor at that line's start, scrolled to the middle of the view. A line past either end
// lands on the nearest one.
export function jumpTo(state: EditorState, line: number): TransactionSpec {
  const at = state.doc.line(Math.min(Math.max(1, Math.floor(line)), state.doc.lines)).from;
  return { selection: { anchor: at }, effects: EditorView.scrollIntoView(at, { y: "center" }) };
}
// A diff, or a file to read and edit. An edited file keeps its buffer when the file changes on disk underneath it,
// and Save (or Ctrl+S) writes it through the engine, which says plainly when it will not write that file.
function go(view: EditorView, line: number) {
  view.dispatch(jumpTo(view.state, line));
  view.focus();
}
export default function Editor({
  name,
  line,
  scope,
  prefs,
  diff,
  rev,
  editable: asked = false,
  draft,
  children,
  fallback,
}: {
  name: string;
  line?: number;
  scope: Data;
  prefs: Prefs;
  diff: boolean;
  rev: number;
  editable?: boolean;
  // Read on the switch to Preview, without copying the document on every keystroke.
  draft?: React.Ref<() => string | undefined>;
  // The file's bar: what the caller shows beside its save state.
  children?: React.ReactNode;
  // What shows in place of a file the editor cannot open as text (binary, or too large), given why.
  fallback?: (error: string) => React.ReactNode;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const view = useRef<EditorView | null>(null);
  const [state, set] = useState<{ kind: "clean" | "edited" | "saving" | "saved" | "failed"; note?: string }>({ kind: "clean" });
  const edited = useRef(false);
  useImperativeHandle(draft, () => () => edited.current ? view.current?.state.doc.toString() : undefined, []);
  const { data, error } = useQuery(via("read", scope), { ...scope, name }, rev);
  // A thread another computer runs, or a guest's view of a shared one, reads its file from there and cannot save it
  // here: it opens read-only.
  const elsewhere = !!useContext(Host) || !!scope.session;
  const editable = asked && !elsewhere;
  // A thread another computer runs gives the file with nothing to compare it with: it opens as a file.
  const compare = diff && data?.before != null;
  async function save() {
    const text = view.current?.state.doc.toString();
    if (text === undefined || !edited.current) return;
    set({ kind: "saving" });
    try {
      await call("rules_save", { ...scope, path: name, text });
      edited.current = false;
      set({ kind: "saved" });
    } catch (e) {
      set({ kind: "failed", note: reason(e) });
    }
  }
  const saving = useRef(save);
  saving.current = save;
  useEffect(() => {
    if (!data || (editable && edited.current)) return;
    const parent = ref.current!;
    // A buffer kept through a refresh gives way once it is saved.
    if (editable) view.current?.destroy();
    const extensions = [
      EditorView.editable.of(editable),
      EditorState.readOnly.of(!editable),
      lineNumbers(),
      prefs.wrap ? EditorView.lineWrapping : [],
      /\.[jt]sx?$/.test(name)
        ? javascript({ typescript: true, jsx: true })
        : [],
      editable
        ? [
            keymap.of([{ key: "Mod-s", preventDefault: true, run: () => (void saving.current(), true) }]),
            EditorView.updateListener.of((u) => {
              if (!u.docChanged) return;
              edited.current = true;
              set({ kind: "edited" });
            }),
          ]
        : [],
    ];
    const margin = 4; // unchanged context lines
    const options = {
      highlightChanges: prefs.words,
      collapseUnchanged: { margin, minSize: 2 * margin },
    };
    const editor =
      compare && prefs.split
        ? new MergeView({
            parent,
            a: { doc: data.before ?? "", extensions },
            b: { doc: data.after, extensions },
            ...options,
          })
        : new EditorView({
            parent,
            doc: data.after,
            extensions: [
              ...extensions,
              compare
                ? unifiedMergeView({
                    original: data.before ?? "",
                    ...options,
                    mergeControls: false,
                  })
                : [],
            ],
          });
    if (editor instanceof EditorView) {
      view.current = editor;
      if (line != null) go(editor, line);
    }
    return () => {
      // An edited buffer outlives a refresh of the file under it.
      if (editable && edited.current) return;
      editor.destroy();
      view.current = null;
    };
  }, [data?.before, data?.after, prefs.wrap, prefs.split, prefs.words, compare, name, editable]);
  // Another chip naming another line of the file already open moves the cursor there.
  useEffect(() => {
    if (view.current && line != null) go(view.current, line);
  }, [line]);
  useEffect(() => () => view.current?.destroy(), []);
  if (!asked)
    return (
      <div className={prefs.compact ? "compact" : ""}>
        <div ref={ref} />
        {error}
      </div>
    );
  const said = {
    clean: "",
    edited: "Edited",
    saving: "Saving…",
    saved: "Saved",
    failed: "Not saved",
  }[state.kind];
  return (
    <>
      <div className="fileBar">
        {children}
        {elsewhere ? (
          <span className="saveState">Read only: this file is on the thread's own computer</span>
        ) : (
          <>
            <span className="saveState" data-state={state.kind} title={state.note}>
              {said}
            </span>
            <button
              className="saveFile"
              title="Save (Ctrl+S)"
              disabled={state.kind !== "edited" && state.kind !== "failed"}
              onClick={() => void save()}
            >
              Save
            </button>
          </>
        )}
      </div>
      {state.kind === "failed" && <p className="saveNote">{state.note}</p>}
      <div className={"scroll" + (prefs.compact ? " compact" : "")}>
        <div ref={ref} />
        {error && fallback ? fallback(error) : error}
      </div>
    </>
  );
}
