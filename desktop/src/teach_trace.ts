type Labeled = { label?: string };
export type Counterexample = { kind: "counterexample"; actual: string; expected: string };
export type TeachStep = Labeled & (
  | { kind: "navigate"; url: string }
  | { kind: "click"; target: string }
  | { kind: "fill"; target: string; value: string; sensitive?: boolean }
  | { kind: "press"; key: string; target?: string }
  | { kind: "assert_text"; text: string }
  | { kind: "scroll" }
  | Counterexample
);

export const REDACTED = "[redacted]";
export const MAX_TEACH_STEPS = 200;
export const sensitiveField = /pass(?:word|phrase|code|wd)?\b|\bpwd\b|secret|token|credential|api[-_\s]?key|private[-_\s]?key|access[-_\s]?key|one[-_\s]?time|\botp\b|\bpin\b|credit[-_\s]?card|cc[-_]|card[-_\s]?(?:no|num|cvv|cvc)|\bcvv\b|\bcvc\b|recovery[-_\s]?code|verification[-_\s]?code|security[-_\s]?code/i;
const assignment = /(?:password|passwd|passphrase|secret|credential|(?:api|private|access)[-_ ]?key|[a-z_-]*token|authorization|cookie)\s*["']?\s*[:=]|\b(?:Bearer|Basic)\s+\S|-----BEGIN .*PRIVATE KEY-----/i;
const knownKey = /\b(?:sk[-_]|pk_live_|gh[pousr]_|github_pat_|xox[baprs]-|AIza|AKIA)[\w-]{8,}|\beyJ[\w-]+\.[\w-]+\.[\w-]+/i;

function redactPlain(text: string): string {
  if (text.length > 2048 || assignment.test(text) || knownKey.test(text)) return REDACTED;
  for (const [word] of text.matchAll(/[\w+/=-]{24,}/g)) {
    if (/\d/.test(word) && /[a-z]/i.test(word) || /^[a-f0-9]{24,}$/i.test(word)
      || (word.length >= 32 && /[a-z]/.test(word) && /[A-Z]/.test(word))) return REDACTED;
  }
  if (/^\s*(?:\d[ -]?){13,19}\s*$/.test(text)) return REDACTED;
  return text;
}

export function redactText(text: string): string {
  if (text.length > 2048) return REDACTED;
  const cleaned = text
    .replace(/https?:\/\/\S+/gi, (url) => safeTeachUrl(url) ?? REDACTED)
    .replace(/(^|[\s("'\[\{])(\/\/[^\s"'<>]+)/g, (_, lead, raw) => {
      const safe = safeTeachUrl("https:" + raw);
      return lead + (safe ? safe.replace(/^https:/, "") : REDACTED);
    })
    .replace(/(^|[\s("'\[\{])(\/[^\s"'<>]*[?#][^\s"'<>]*)/g, (_, lead, raw) => {
      const safe = safeTeachUrl("https://local.invalid" + raw);
      return lead + (safe ? safe.replace(/^https:\/\/local\.invalid/, "") : REDACTED);
    });
  return redactPlain(cleaned);
}

// Query strings and fragments can hold arbitrary sign-in state, including keys with no recognizable prefix.
export function safeTeachUrl(input: string): string | null {
  try {
    const url = new URL(input);
    if (!["http:", "https:"].includes(url.protocol) || redactPlain(url.hostname) === REDACTED) return null;
    const parts = url.pathname.split("/");
    const path = parts.map((part, i) => {
      const decoded = decodeURIComponent(part);
      const previous = decodeURIComponent(parts[i - 1] ?? "");
      return redactPlain(decoded) === REDACTED || (i > 0 && sensitiveField.test(previous) && part)
        ? REDACTED : part;
    }).join("/");
    return url.origin + (path.length <= 2048 ? path : "/" + REDACTED);
  } catch {
    return null;
  }
}

function cleanStep(step: TeachStep): TeachStep | undefined {
  const label = step.label ? { label: redactText(step.label) } : {};
  switch (step.kind) {
    case "navigate": {
      const url = safeTeachUrl(step.url);
      return url ? { kind: "navigate", url, ...label } : undefined;
    }
    case "click": return { kind: "click", target: redactText(step.target), ...label };
    case "fill": {
      const value = step.sensitive ? REDACTED : redactText(step.value);
      return { kind: "fill", target: redactText(step.target), value, ...(value === REDACTED ? { sensitive: true } : {}), ...label };
    }
    case "press": return { kind: "press", key: redactText(step.key), ...(step.target ? { target: redactText(step.target) } : {}), ...label };
    case "assert_text": return { kind: "assert_text", text: redactText(step.text), ...label };
    case "counterexample": return { kind: "counterexample", actual: redactText(step.actual), expected: redactText(step.expected), ...label };
    case "scroll": return undefined;
  }
}

export function compressSteps(steps: readonly TeachStep[]): TeachStep[] {
  const result: TeachStep[] = [];
  for (const raw of steps) {
    const next = cleanStep(raw);
    if (!next) continue;
    const previous = result.at(-1);
    if (next.kind === "fill" && previous?.kind === "fill" && next.target === previous.target) {
      result[result.length - 1] = previous.label && !next.label ? { ...next, label: previous.label } : next;
    } else if (next.kind !== "navigate" || previous?.kind !== "navigate" || next.url !== previous.url) {
      result.push(next);
    }
  }
  return result;
}

export function isSkillSlug(value: string): boolean {
  return value.length > 0 && value.length <= 64 && !/[^a-z0-9-]/.test(value) && /[a-z0-9]/.test(value)
    && !/^(?:con|prn|aux|nul|com[0-9]|lpt[0-9])$/.test(value) && redactText(value) !== REDACTED;
}

const oneLine = (text: string) => text.replace(/[\s\u0000-\u001f]+/g, " ").trim();
function literal(text: string): string {
  const content = oneLine(text);
  const fence = "`".repeat(1 + Math.max(0, ...(content.match(/`+/g) ?? []).map((run) => run.length)));
  return fence + " " + content + " " + fence;
}

export function stepInstruction(step: TeachStep): string {
  const label = step.label ? literal(step.label) + " (" : "";
  const target = (selector: string) => label + literal(selector) + (label ? ")" : "");
  switch (step.kind) {
    case "navigate": return "Navigate to " + target(step.url) + ".";
    case "click": return "Click " + target(step.target) + ".";
    case "fill": return "Fill " + target(step.target) + " with " +
      (step.sensitive ? "the required value from the user or an approved credential source." : literal(JSON.stringify(step.value)) + ".");
    case "press": return "Press " + literal(step.key) + (step.target ? " on " + target(step.target) : "") + ".";
    case "assert_text": return "Confirm the page shows " + literal(step.text) + ".";
    case "counterexample": return "Expected " + literal(step.expected) + " after observing " + literal(step.actual) + ".";
    case "scroll": return "";
  }
}

export function synthesizeSkillMarkdown({ name, description, steps, counterexample }: {
  name: string;
  description: string;
  steps: readonly TeachStep[];
  counterexample?: Counterexample;
}): string {
  if (!isSkillSlug(name)) throw Error("Enter a lowercase skill slug of up to 64 characters.");
  const safe = compressSteps(counterexample ? [...steps, counterexample] : steps);
  const actions = safe.filter((step) => step.kind !== "assert_text" && step.kind !== "counterexample");
  const checks = safe.filter((step) => step.kind === "assert_text");
  const examples = safe.filter((step) => step.kind === "counterexample");
  return [
    "---", "name: " + JSON.stringify(name), "description: " + JSON.stringify(oneLine(redactText(description))), "---",
    "", '# ' + name, "", '## Steps', "",
    ...actions.map((step, i) => (i + 1) + ". " + stepInstruction(step)),
    "", '## Verification', "",
    ...(checks.length ? checks.map((step) => "- " + stepInstruction(step)) : ["- Confirm the final page matches the intended outcome."]),
    ...(examples.length ? ["", '## Do NOT / Counterexample', "", ...examples.flatMap((step) => [
      "- Actual: " + literal(step.actual),
      "- Expected: " + literal(step.expected),
    ])] : []),
    "",
  ].join("\n");
}

export function projectRuleFromSkill(markdown: string): string {
  const [, , description, , , title, ...body] = markdown.split("\n");
  return [title.replace(/^# /, '## Browser flow: '), "", '### When to use', "", literal(JSON.parse(description.slice("description: ".length))),
    ...body.map((line) => line.replace(/^## /, '### '))].join("\n");
}
