import { useCallback, useEffect, useRef, useState } from "react";
import { reason, subscribe, type UpdateOffer, type UpdateResume } from "./api";
import { CloudArrowDown } from "./icons";

/** Three whole numbers compared in order; anything else sorts lowest. */
export function newer(a: string | null | undefined, b: string) {
  const parse = (v: string) => /^v?(\d+)\.(\d+)\.(\d+)$/.exec(v)?.slice(1).map(Number);
  const x = parse(a ?? ""), y = parse(b);
  if (!x || !y) return false;
  for (let i = 0; i < 3; i++) if (x[i] !== y[i]) return x[i] > y[i];
  return false;
}
export const atLeast = (have: string | null | undefined, want: string) => have === want || newer(have, want);

export type Step =
  | { kind: "idle" }
  | { kind: "download"; done: number; total: number }
  | { kind: "relaunch" }
  | { kind: "error"; message: string };

/** The update this computer may install, its progress, and the install that saves the open thread first. */
export function useUpdate(resume: () => UpdateResume) {
  const [offer, setOffer] = useState<UpdateOffer | null>(null);
  const [step, setStep] = useState<Step>({ kind: "idle" });
  const latest = useRef(resume);
  latest.current = resume;
  const bridge = window.nova.update;
  const install = useCallback(async () => {
    if (!bridge) return;
    setStep({ kind: "download", done: 0, total: 0 });
    try {
      await bridge("install", latest.current());
      setStep({ kind: "relaunch" });
    } catch (e) {
      setStep({ kind: "error", message: reason(e) });
    }
  }, [bridge]);
  const current = useRef(offer);
  current.current = offer;
  useEffect(() => {
    if (!bridge) return;
    let live = true;
    bridge("check").then((o) => live && setOffer(o), () => {});
    const offs = [
      subscribe("update://available", (o) => setOffer(o)),
      subscribe("update://progress", (p) =>
        setStep((s) => (s.kind === "download" ? { kind: "download", done: p.done, total: p.total } : s))),
      // Another of the person's computers asked this one to update: it installs only the release its own check found.
      window.nova.listen(({ topic, payload }) => {
        if (topic === "connect://update" && current.current && atLeast(current.current.latest, payload?.version))
          void install();
      }),
    ];
    return () => {
      live = false;
      offs.forEach((off) => off());
    };
  }, [bridge, install]);
  return { offer, step, install, clear: () => setStep({ kind: "idle" }) };
}

export function UpdateRail({ offer, open, expanded }: { offer: UpdateOffer | null; open: () => void; expanded: boolean }) {
  if (!offer) return null;
  return (
    <button className="updateRail" title={"Update to v" + offer.latest} aria-haspopup="dialog"
      aria-expanded={expanded} data-trigger onClick={open}>
      <CloudArrowDown />
      <i className="updateDot" aria-hidden="true" />
    </button>
  );
}
