// Nova's own corner of a page: an isolated world. It sees the page's elements, the page sees nothing of it.
// It answers questions about one element, keeps an agent's press from landing on the wrong thing, and knows which
// fields hold secrets.
(() => {
  if (globalThis.nova) return;

  // What lies on a card, and a code that is good for once. Few sites say it in the way that browsers read, so what they call
  // the field counts too, and a number that can only be one of a card.
  const cards = new Set();
  // The words that only stand beside or above a field, up to the next field.
  const beside = (el) => {
    for (let at = el, up = 0; at && up < 3; at = at.parentElement, up++) {
      for (let it = at.previousSibling; it; it = it.previousSibling) {
        if (it.localName === "input" || it.querySelector?.("input")) return "";
        const words = SILENT.test(it.localName ?? "") ? "" : (it.textContent ?? "").trim();
        if (words) return words.length < 60 ? words : "";
      }
    }
    return "";
  };
  const SILENT = /^(script|style|template|noscript)$/;
  const calls = (el, what) => {
    const by = (el.getAttribute("aria-labelledby") ?? "").split(/\s+/).filter(Boolean).map((id) => document.getElementById(id)?.textContent);
    const all = [el.autocomplete, el.name, el.id, el.placeholder, el.title, el.getAttribute("aria-label"), ...by, ...[...(el.labels ?? [])].map((it) => it.textContent)];
    return [...all, el.labels?.length || by.length ? "" : beside(el)].some((it) => what.test((it ?? "").toLowerCase().replace(/[^\p{L}\d]/gu, "")));
  };
  const isNumber = (words) => {
    const all = words.replace(/[ -]/g, "");
    if (!/^(3[47]\d{13}|4\d{12}(\d{3}){0,2}|(5[1-5]|2[2-7]|6\d)\d{14})$/.test(all)) return false;
    // The last digit is a check of the others.
    const twice = (n) => (n > 4 ? n * 2 - 9 : n * 2);
    return [...all].reverse().reduce((sum, it, n) => sum + (n % 2 ? twice(+it) : +it), 0) % 10 === 0;
  };
  const NUMBER = /card(number|num|nr|no$)|kartennummer|(^|[^a])cc(number|num)/;
  const isTyped = (el) => el.localName === "input" && !/^(button|submit|reset|checkbox|radio|file|image|range|color|hidden)$/.test(el.type);
  const isCard = (el) => {
    if (!isTyped(el)) return false;
    if (cards.has(el)) return true;
    if (/\bcc-(number|csc|exp)(\s|$)/.test(el.autocomplete || "") || calls(el, NUMBER) ||
      calls(el, /card(code|verification)|cccsc|cvc|cvv|^csc|^securitycode/) || (el.type !== "password" && isNumber(el.value))) cards.add(el);
    return cards.has(el);
  };
  // Some shops split the number into boxes of four. Then the first says what it is, or all of them do together. The longest
  // has nineteen digits, so ten boxes of two are the most that can hold one, and nothing is looked for behind them.
  const boxes = (all) => {
    const small = (el) => /^(text|tel|number|password)$/.test(el.type) && el.maxLength > 1 && el.maxLength < 7;
    const words = all.map((el) => (small(el) ? el.value : null)), whole = [];
    all.forEach((first, n) => {
      if (words[n] === null) return;
      const row = [first];
      for (let number = words[n], at = n + 1; at < n + 10 && (words[at] ?? null) !== null && all[at].form === first.form; at++) {
        row.push(all[at]);
        number += words[at];
        // Its code or date can stand right behind it.
        if (row.length > 2 && isNumber(number)) { row.forEach((el) => cards.add(el)); whole.push(number); }
      }
      if (row.length > 2 && calls(first, NUMBER)) row.slice(0, 5).filter((el) => el.maxLength === first.maxLength).forEach((el) => cards.add(el));
    });
    return whole;
  };
  const isCode = (el) => el.localName === "input" && (/one-time-code/.test(el.autocomplete || "") ||
    calls(el, /onetime(code|pass)|^otp|otp$|otpcode|totp|twofactor|^(2|m)fa|(verification|authenticat(or|ion))code/));

  // Secrets: a field that is or was a password, a card or a code, and the last thing typed into it.
  const secret = new Map();
  const isSecret = (el) => {
    if (!el || el.nodeType !== 1 || !("value" in el)) return false;
    if (el.type === "password" || /password/.test(el.autocomplete || "") || isCard(el) || isCode(el) || secret.has(el)) {
      secret.set(el, el.value || secret.get(el) || "");
      return true;
    }
    return false;
  };
  // The code of a card, its date and a box with four of its digits are hidden where they stand. In the words of the page
  // they are nothing by themselves: a year, or the end by which one knows one's card.
  const isAlone = (el, words) => cards.has(el) && !isNumber(words);
  const inner = (e) => e.composedPath()[0];
  // Those that a person wrote, or that Nova filled in for them. An agent gets the page without. A card stays: it belongs to
  // what the person is buying there, and the agent does not see it.
  const persons = new Set();
  let typed = false;
  // A site may send for a long time what it was given.
  const given = (files) => { if (files?.length && globalThis.novaTyped) novaTyped("given"); };
  addEventListener("change", (e) => { if (e.isTrusted) given(inner(e).files); }, true);
  addEventListener("drop", (e) => { if (e.isTrusted) given(e.dataTransfer?.files); }, true);
  // The fields that a hand wrote into, the person's or an agent's. What a site writes into its own it can write again.
  const touched = new Set();
  // What stands in a closed part of a page nobody sees, so it counts as some. And a picture is something, too.
  const left = (el) => "value" in el ? el.value || el.defaultValue
    : !el.isContentEditable || (el.textContent || "").trim() || el.querySelector?.("img, picture, svg, video, audio, canvas, object, embed");
  // What is chosen, and how the page had it before a hand came. Of those that go round together one lets go of another.
  const chosen = (el) => el?.localName === "select" ? [...el.options].map((it) => it.selected).join()
    : el?.localName !== "input" ? undefined : /^(checkbox|radio)$/.test(el.type) ? el.checked : /^(color|range)$/.test(el.type) ? el.value : undefined;
  const together = (el) => el.type !== "radio" || !el.name ? [el]
    : [...(el.form?.elements ?? el.getRootNode().querySelectorAll("input"))].filter((it) => it.type === "radio" && it.name === el.name);
  const had = new WeakMap();
  const comes = (e) => {
    const at = inner(e), el = at.closest?.("label")?.control ?? at.closest?.("select") ?? at;
    if (e.isTrusted && chosen(el) !== undefined) for (const it of together(el)) if (!had.has(it)) had.set(it, chosen(it));
  };
  for (const kind of ["pointerdown", "keydown"]) addEventListener(kind, comes, true);
  const other = (el) => together(el).some((it) => !had.has(it) || had.get(it) !== chosen(it));
  // What was typed would be lost if the page were put away. A frame cannot say that nothing is left: another one may have some.
  const marks = (el, some) => {
    touched[some ? "add" : "delete"](el);
    const now = touched.size > 0;
    if (typed === now || !globalThis.novaTyped || !now && window !== top) return;
    typed = now;
    novaTyped(!now ? "none" : window === top ? "" : "inside");
  };
  addEventListener("input", (e) => {
    if (isSecret(inner(e)) && e.isTrusted && !keys && !isCard(inner(e))) persons.add(inner(e));
    const el = inner(e), choice = chosen(el) !== undefined, it = choice ? together(el)[0] : el;
    if (e.isTrusted || touched.has(it)) marks(it, !e.isTrusted || (choice ? other(el) : left(el)));
  }, true);
  // An editor of a site may take the key and write the letter itself, and then there is no input.
  const isWritten = (el) => el.isContentEditable || el.localName === "textarea"
    || el.localName === "input" && !/^(button|checkbox|color|file|image|radio|range|reset|submit)$/.test(el.type);
  addEventListener("keydown", (e) => {
    // With Ctrl and Alt together a keyboard writes its third letters.
    if (e.isTrusted && e.key?.length === 1 && !e.metaKey && !!e.ctrlKey === !!(e.ctrlKey && e.altKey) && isWritten(inner(e))) marks(inner(e), true);
  }, true);
  addEventListener("paste", (e) => { if (e.isTrusted && isWritten(inner(e))) marks(inner(e), true); }, true);
  // A page that was only read goes sooner than one in which a hand did something. The wheel only reads, and Ctrl leads out of
  // the tab. One with a sound went or stopped because somebody wanted that, also by a key that no page hears of.
  let did = null;
  const does = (e) => {
    const here = location.href.split("#")[0];
    if (!e.isTrusted || did === here || !globalThis.novaTyped) return;
    did = here;
    novaTyped("did");
  };
  addEventListener("pointerdown", does, true);
  addEventListener("keydown", (e) => { if (!e.ctrlKey && !e.metaKey && !/^(Alt|AltGraph|CapsLock|Control|Meta|Shift)$/.test(e.key)) does(e); }, true);
  for (const kind of ["play", "pause"]) addEventListener(kind, (e) => { if (inner(e).muted === false) does(e); }, true);
  // Of one in a frame nobody else can say it.
  addEventListener("load", () => { if (document.contentType === "application/pdf") globalThis.novaTyped?.("paper"); });
  // The engine of a Mac stops a silent film that nobody sees, and does not go on with it when the page slept meanwhile.
  const stopped = new Set();
  addEventListener("pause", (e) => { if (document.hidden && inner(e).muted && !inner(e).ended) stopped.add(inner(e)); }, true);
  addEventListener("play", (e) => stopped.delete(inner(e)), true);
  addEventListener("visibilitychange", () => {
    if (document.hidden) return;
    for (const film of stopped) if (film.isConnected) film.play().catch(() => {});
    stopped.clear();
  }, true);
  // A site renews its session with whatever it fetches by itself, and nobody else says so.
  // Nova looks at once and again when this may be said anew. A clock in here stands still where nobody sees the page.
  let fetched = -Infinity;
  new PerformanceObserver(() => {
    if (performance.now() - fetched < 4000) return;
    fetched = performance.now();
    globalThis.novaSigns?.(JSON.stringify({ fetched: true }));
  }).observe({ type: "resource" });
  // A page names its icons before all of it is there, and some change them for a count or a state.
  if (globalThis.novaIcons && window === top) {
    const its = (n) => n.localName === "link" && /icon/i.test(n.rel), dark = matchMedia("(prefers-color-scheme: dark)");
    let later = 0;
    const soon = () => { later ||= setTimeout(() => { later = 0; novaIcons(); }, 1000); };
    const begins = () => {
      if (!document.head) return;
      novaIcons();
      dark.addEventListener("change", soon);
      new MutationObserver((all) => {
        if (all.some((m) => its(m.target) || [...m.addedNodes, ...m.removedNodes].some(its))) soon();
      }).observe(document.head, { subtree: true, childList: true, attributes: true, attributeFilter: ["href", "rel", "sizes", "media", "type"] });
    };
    if (document.readyState === "loading") addEventListener("DOMContentLoaded", begins, { once: true });
    else begins();
  }
  new MutationObserver((all) => {
    for (const m of all) if (m.oldValue === "password") secret.set(m.target, m.target.value || "");
  }).observe(document, { subtree: true, attributes: true, attributeFilter: ["type"], attributeOldValue: true });
  // Secrets of the documents before this one, and of fields that were emptied.
  const before = new Set();
  const secrets = (more = []) => {
    for (const s of more) before.add(s);
    const inputs = everywhere("input"), numbers = boxes(inputs);
    for (const el of inputs) isSecret(el);
    const all = [...secret].filter(([el, s]) => s && !isAlone(el, s)).map(([, s]) => s);
    // A site writes the number of a card in its own way.
    for (const s of [...all, ...numbers].filter(isNumber).map((s) => s.replace(/[ -]/g, ""))) {
      // In fours, and one of fifteen digits as it stands on the card.
      const parts = s.length === 15 ? [s.slice(0, 4), s.slice(4, 10), s.slice(10)] : s.match(/.{1,4}/g);
      all.push(s, parts.join(" "), parts.join("-"));
    }
    // As it would stand in an address, too.
    return [...new Set(all.flatMap((s) => [s, encodeURIComponent(s), new URLSearchParams({ s }).toString().slice(2)]))];
  };
  const known = () => [...new Set([...secrets(), ...before])].sort((a, b) => b.length - a.length);
  // Whoever looks for words in the page looks in this. Else a secret could be found letter by letter.
  const mask = (text, all = known()) => {
    for (const s of all) {
      if (text === s || s.length >= 4) text = text.replaceAll(s, "(hidden)");
      // In capitals it is as good. A short one stands by chance in many a word.
      if (s.length >= 6 && lower(text).includes(lower(s))) text = text.replace(new RegExp(s.replace(/[\\^$.*+?()[\]{}|/]/g, "\\$&"), "giu"), "(hidden)");
    }
    return text;
  };
  const lower = (s) => s.toLowerCase();
  // Letter by letter it can be read as well, so this is what of a text counts there.
  const tight = (s) => lower(s.replace(/[\s\p{P}\p{S}\p{C}]+/gu, ""));
  const apart = (more = []) => [...new Set([...known(), ...more].map(tight).filter((s) => s.length >= 6))];
  // Says of an element whether it holds a part of a secret and the letters around it the rest: one by one they could be read.
  const splits = (more) => {
    const long = apart(more), all = [];
    for (const seen of long.length ? [false, true] : []) {
      const from = [], signs = [], next = [document.documentElement];
      let text = "";
      const adds = (words, el) => {
        const s = tight(words);
        text += s;
        for (let n = 0; n < s.length; n++) from.push(el);
        if (!s && words.trim()) signs.push([text.length, el]);
      };
      for (let it; (it = next.pop()); ) {
        if (it.nodeType === 3) {
          if (!seen || it.parentElement?.getClientRects().length) adds(it.data, it.parentNode);
        } else if (it.nodeType !== 1 || !SILENT.test(it.localName)) {
          if (/^(input|textarea)$/.test(it.localName)) adds(String(it.value), it);
          else next.push(...[...(it.shadowRoot ?? it).childNodes].reverse());
        }
      }
      for (const s of long) for (let at = text.indexOf(s); at >= 0; at = text.indexOf(s, at + 1)) {
        const holds = new Map();
        for (let el of from.slice(at, at + s.length)) for (; el; el = el.parentNode ?? el.host) holds.set(el, (holds.get(el) ?? 0) + 1);
        all.push([s.length, holds, new Set(signs.filter(([n]) => n >= at && n <= at + s.length).map(([, el]) => el))]);
      }
    }
    return (el) => all.some(([whole, holds, signs]) => (holds.has(el) ? holds.get(el) < whole : signs.has(el)));
  };
  const cover = (on) => {
    secrets();
    // Who covers them can be stopped in the middle, and the person goes on in this page.
    clearTimeout(cover.ends);
    if (on) cover.ends = setTimeout(() => cover(false), 3000);
    for (const el of secret.keys()) {
      if (on) el.style.setProperty("-webkit-text-security", "disc", "important");
      else el.style.removeProperty("-webkit-text-security");
    }
  };
  const isCovered = (el) => el.style.getPropertyValue("-webkit-text-security") === "disc";

  // Whoever watches an agent at work gets a new picture when something changed here, and the page itself says so: nobody has
  // to ask while it rests. What only Nova does for a picture is no change.
  const STIRS = ["scroll", "input", "change", "load", "resize", "focusin", "focusout", "pointerover", "pointerdown", "play", "seeked",
    "transitionrun", "transitionend", "animationstart", "animationend"];
  const WATCHES = 5000;
  let stirred = 0, hears = null, eyes = null, asked = 0;
  const stirs = () => {
    stirred++;
    if (hears) return asked = performance.now(), hears();
    // Nobody came back for a while, so nobody looks any more.
    if (eyes && performance.now() - asked > WATCHES) {
      eyes.disconnect();
      eyes = null;
      for (const kind of STIRS) removeEventListener(kind, stirs, true);
    }
  };
  const watches = () => {
    asked = performance.now();
    if (!eyes) {
      stirred++;
      eyes = new MutationObserver((all) => { if (all.some((m) => m.attributeName !== "style" || !secret.has(m.target))) stirs(); });
      for (const kind of STIRS) addEventListener(kind, stirs, { capture: true, passive: true });
    }
    for (const root of [document, ...everywhere("*").filter((el) => el.shadowRoot).map((el) => el.shadowRoot)]) {
      eyes.observe(root, { subtree: true, childList: true, attributes: true, characterData: true });
    }
  };
  // A film, a drawing and what the sheet of styles moves go on without a word.
  const goesOn = () => document.getAnimations().some((it) => it.playState === "running") ||
    everywhere("video, canvas, img[src*='.gif']").some((el) => (el.localName !== "video" || !el.paused && !el.ended) && isSeen(el));

  // Signing in. Nova hears whether a form for it stands here, and what the person sent it with.
  const isSeen = (el) => [...el.getClientRects()].some((r) => r.width > 1 && r.height > 1) && getComputedStyle(el).visibility === "visible";
  // Also in the shadows that a site lets one look into, one in the other.
  const everywhere = (path, root = document) => [...root.querySelectorAll(path),
    ...[...root.querySelectorAll("*")].flatMap((el) => el.shadowRoot ? everywhere(path, el.shadowRoot) : [])];
  const fields = () => [...document.querySelectorAll("input")].filter((el) => !el.disabled && isSeen(el));
  // A code that is good for once, and what lies on a card, are nothing to keep.
  const asksWords = (el) => (el.type === "password" || secret.has(el)) && !/cc-/.test(el.autocomplete || "") && !isCard(el) && !isCode(el);
  const isName = (el) => /^(text|email|tel)$/.test(el.type) && !secret.has(el);
  const whose = (pass) => {
    const all = (pass?.form ? [...pass.form.elements].filter((el) => el.localName === "input" && isSeen(el)) : fields()).filter(isName);
    return all.find((el) => /username/.test(el.autocomplete || "")) ||
      (pass && (all.find((el) => el.type === "email") || all.filter((el) => el.compareDocumentPosition(pass) & 4).at(-1)));
  };
  // What sends the form: a button in it, or the next one where no form is around it, that says "sign in" or "next". One that
  // says anything else may do anything else, and so may "next" and its like where one is signed in already. `sure`: so it is.
  const SIGNS = /^((sign|log)[ -]?(in|on)|anmelden|einloggen|connexion|se connecter|iniciar sesi[oó]n|acceder|entrar|accedi|inloggen|zaloguj( si[eę])?|logga in)(?![\p{L}\p{N}])/iu;
  const GOES = /^(next|continue|submit|enter|weiter|suivant|continuer|siguiente|continuar|avanti|volgende|dalej)[^\p{L}\p{N}]*$/iu;
  const OTHERS = /(?<!\p{L})(with(out)?|using|via|as|another|different|other|later|passkey|code|link|sso|qr|mit|ohne|als|avec|sans|con|sin|com|sem|met|z|med)(?!\p{L})/iu;
  const BUTTONS = "button, input[type=submit], input[type=button], input[type=image], [role=button]";
  const isSent = (el) => !!el.form && /^(submit|image)$/.test(el.type);
  const buttons = (at) => [...new Set(at.form ? [...at.form.querySelectorAll(BUTTONS), ...[...at.form.elements].filter((el) => el.matches(BUTTONS))]
    : [...document.querySelectorAll(BUTTONS)].filter((el) => !el.form))].filter(isSeen);
  const sender = (at, sure) => {
    const all = buttons(at).filter((el) => {
      const says = (el.innerText || (el.localName === "input" && el.value) || el.getAttribute("aria-label") || el.alt || el.title || "").trim();
      return (SIGNS.test(says) || !sure && GOES.test(says)) && !OTHERS.test(says);
    });
    const after = (el) => at.compareDocumentPosition(el) & 4;
    const first = (them) => them.find(after) ?? them[0];
    return first(all.filter(isSent)) ?? first(all) ?? null;
  };
  // Where all of it can go: as the form says it, and as its button does.
  const goals = (at, sure) => {
    if (!at.form) return [];
    const own = sender(at, sure), says = [at.form.getAttribute("action")];
    if (own && isSent(own) && own.hasAttribute("formaction")) says.push(own.getAttribute("formaction"));
    return says.filter((to) => !/^\s*javascript:/i.test(to ?? "")).map((to) => {
      try { return to?.trim() ? new URL(to, document.baseURI).href : location.href; } catch { return "about:blank"; }
    });
  };
  const same = (one, two) => one.length === two.length && one.every((it, n) => it === two[n]);
  // A press of Nova's that is on its way. Who sends it is the site's own script, or the engine where that does not: then the
  // password goes only where nobody writes it into an address, and only to where it was to go. This one hears of it last.
  let press = null;
  const sends = (e) => {
    if (!press || e.target !== press.at.form || e.defaultPrevented) return;
    const how = e.submitter?.getAttribute("formmethod") ?? e.target.getAttribute("method") ?? "";
    if (how.trim().toLowerCase() === "post" && same(goals(press.at, press.sure), press.to)) return;
    e.preventDefault();
    press.stops("press");
  };
  // From their own hand on it is the person's.
  for (const kind of ["pointerdown", "keydown", "click"]) addEventListener(kind, (e) => { if (e.isTrusted) press = null; }, true);
  // What stands around the form, and what of it says that something is wrong.
  const about = (el) => ((el.form ?? el).parentElement ?? el).innerText ?? "";
  const alarms = () => [...document.querySelectorAll("[role=alert], [aria-live=assertive]")].filter(isSeen).map((el) => el.innerText.trim()).filter(Boolean).join("\n");
  const isWrong = (el) => el.getAttribute("aria-invalid") === "true";
  // What Nova sent last, and how all of it stood before.
  let tried = null;
  // One of those that ask whether a person is there, as large as one sees them.
  const isRobot = () => [...document.querySelectorAll("iframe")].some((el) =>
    /recaptcha\/(api2|enterprise)\/bframe|hcaptcha\.com|challenges\.cloudflare\.com|arkoselabs|funcaptcha|captcha-delivery/.test(el.src) && isSeen(el) && el.getBoundingClientRect().height > 50);
  // The engine of Windows gives us the way to say it a moment after the document began. Until then it all waits here, in its
  // order.
  const unsaid = [];
  const allSaid = () => {
    while (unsaid.length && globalThis.novaSigns) novaSigns(JSON.stringify(unsaid.shift()));
    return !unsaid.length;
  };
  const again = (times) => setTimeout(() => { if (!allSaid() && times < 60) again(times + 1); }, times < 30 ? 10 : 100);
  const signs = (what) => {
    unsaid.push(what);
    if (!allSaid() && unsaid.length === 1) again(0);
  };
  // What is not said by then goes with the document, and a site can put a secret into the next address as soon as it hears of
  // it. So where Nova is about to listen the site hears of it behind Nova, and after three seconds in any case.
  const waits = new Set();
  const behindNova = (e, goes) => {
    const el = inner(e);
    if (!globalThis.novaComes || window !== top || !e.isTrusted || !secrets().length || allSaid()) return;
    e.preventDefault();
    e.stopImmediatePropagation();
    if (waits.has(el)) return;
    waits.add(el);
    const end = performance.now() + 3000;
    const look = () => {
      if (!allSaid() && performance.now() < end) return setTimeout(look, 10);
      if (unsaid.length) globalThis.novaComes = false;
      waits.delete(el);
      if (el.isConnected) goes(el);
    };
    look();
  };
  // The site can show them from the moment they are written, and nobody may have looked at this page. When it goes is too
  // late, and so is Enter: the address of the next one can be there before the word of it. So Nova knows them letter by
  // letter, and only what they are at last is kept.
  addEventListener("input", (e) => {
    if (inner(e).localName !== "input" || !isSecret(inner(e))) return;
    signs({ writes: secrets() });
    behindNova(e, (el) => el.dispatchEvent(new InputEvent("input", { bubbles: true, composed: true })));
  }, true);
  const hide = () => {
    const hides = secrets();
    if (hides.length) signs({ hides });
  };
  addEventListener("change", (e) => { if (inner(e).localName === "input" && isSecret(inner(e))) hide(); }, true);
  addEventListener("submit", (e) => {
    hide();
    behindNova(e, (form) => form.requestSubmit(e.submitter?.isConnected ? e.submitter : null));
  }, true);
  // One that a script sends is no `submit`, and what a script wrote into it was no `input`.
  addEventListener("formdata", hide, true);
  addEventListener("pagehide", hide);
  // Where passwords for programs are made, one stands there as four groups of four letters. Which site it is Nova asks itself.
  const makes = () => window === top && /^(\/u\/\d+)?\/apppasswords\/?$/.test(location.pathname);
  const made = () => {
    const all = new Set();
    for (const el of document.querySelectorAll("body *")) {
      const text = el.textContent;
      if (text.length > 60 || !isSeen(el)) continue;
      const words = text.replace(/\s+/g, " ").trim();
      // Drawn letter by letter the groups may stand apart by their look alone.
      if (/^([a-z]{4} ){3}[a-z]{4}$/.test(words) || (/^[a-z]{16}$/.test(words) && el.querySelectorAll("span").length >= 4)) all.add(words.replaceAll(" ", ""));
    }
    // Of two nobody can say which is the new one.
    return all.size === 1 ? [...all][0] : null;
  };
  // Where an app of one's own stands at Slack its number does, too, and secrets beside it. Only what looks like that number
  // leaves the page, and only when the app is Nova.
  const apps = () => window === top && /^\/apps\/A[A-Z0-9]+(\/|$)/.test(location.pathname);
  const app = () => {
    const all = new Set();
    let ours = false;
    for (const el of document.querySelectorAll("body *")) {
      if (el.childElementCount || el.type === "password") continue;
      const words = (el.localName === "input" ? el.value : el.textContent).trim();
      if (words === "Nova") ours = true;
      else if (/^\d{5,20}\.\d{5,20}$/.test(words) && isSeen(el)) all.add(words);
    }
    return ours && all.size === 1 ? [...all][0] : null;
  };
  if (window === top) {
    let form = null, waits = false, far = 0, had = null;
    const look = () => {
      waits = false;
      if (apps()) {
        const it = app();
        if (it && it !== had) signs({ app: had = it });
        // What is written into a field by the page itself is no change that anybody hears of.
        if (!it) setTimeout(soon, 1000);
      }
      if (far || makes()) {
        const late = performance.now() > 3000;
        const now = !makes() ? 0 : made() ? 3 : fields().some((el) => isName(el) || asksWords(el)) || !late ? 1 : 2;
        if (now !== far) signs({ makes: far = now });
        if (!late) setTimeout(soon, 3000);
      }
      // Most pages have none, and where things stand is only asked where it matters.
      const may = [...secret.keys()].some((el) => !isCard(el)) || document.querySelector("input[type=password], input[autocomplete*=username], input[autocomplete*=one-time-code]");
      // One that is only out of sight, with the password in it, may come back: 3. A code alone: 4.
      const holds = () => [...document.querySelectorAll("input")].some((el) => asksWords(el) && el.value);
      const now = !may ? 0 : fields().some(asksWords) ? 2 : whose() ? 1 : holds() ? 3 : fields().some((el) => /one-time-code/.test(el.autocomplete || "")) ? 4 : 0;
      if (now !== form) signs({ form: form = now });
    };
    const soon = () => { if (!waits) waits = !!setTimeout(look, 250); };
    const begin = () => {
      look();
      new MutationObserver(soon).observe(document, { subtree: true, childList: true, attributes: true, attributeFilter: ["type", "class", "style", "hidden", "disabled"] });
    };
    if (document.readyState === "loading") addEventListener("DOMContentLoaded", begin, { once: true });
    else begin();
    // A form that came back this moment took nothing either, though the person goes before the next look.
    addEventListener("pagehide", () => waits && look());

    const sent = () => {
      const all = fields().filter((el) => asksWords(el) && el.value), name = whose(all[0])?.value.trim() ?? "";
      // Who takes a new one writes it twice.
      const pass = all.find((el) => /new-password/.test(el.autocomplete || "")) ||
        (all.length > 1 && all.at(-1).value === all.at(-2).value ? all.at(-1) : all[0]);
      if (pass) signs({ name, words: pass.value });
      else if (name) signs({ name });
    };
    addEventListener("submit", (e) => e.isTrusted && sent(), true);
    addEventListener("keydown", (e) => e.isTrusted && e.key === "Enter" && inner(e).localName === "input" && sent(), true);
    addEventListener("click", (e) => {
      const it = e.isTrusted && inner(e).closest?.("button, a, [role=button], [type=submit], [type=button], [type=image]");
      // A link that leads somewhere is a way out, not in.
      const leads = it?.localName === "a" && /^http/.test(it.protocol) && it.getAttribute("href")[0] !== "#";
      if (it && !leads) sent();
    }, true);
  }

  // Some pages draw their rows anew all the time. What was taken hold of is then gone, and the very same stands in its
  // place: the hand goes on to that one, as a person's would, however slow the computer is just now.
  const held = new WeakMap(), newer = new WeakMap();
  const hold = (el) => {
    const up = [];
    for (let at = el; at.parentElement; at = at.parentElement) {
      up.push([at.parentElement, [...at.parentElement.childNodes].indexOf(at)]);
    }
    held.set(el, { up, words: el.parentElement?.textContent });
  };
  // What went since the last look began: whoever looks for a name takes hold of it only later, and it is to be found then.
  const went = new Map(), LOOKS = 5000, MOST = 20000;
  let looked = 0;
  const goes = new MutationObserver((all) => {
    if (performance.now() - looked > LOOKS) return goes.disconnect(), went.clear();
    for (const m of all) {
      const from = [...m.target.childNodes].indexOf(m.previousSibling) + 1;
      m.removedNodes.forEach((top, i) => went.set(top, [m.target, from + i]));
    }
    for (const top of went.keys()) if (went.size > MOST) went.delete(top); else break;
  });
  const follows = () => {
    looked = performance.now();
    goes.observe(document, { subtree: true, childList: true });
    // A page that rests from now on says nothing more.
    clearTimeout(follows.ends);
    follows.ends = setTimeout(() => { goes.disconnect(); went.clear(); }, LOOKS);
  };
  const stood = (el) => {
    const up = [];
    let top = el;
    for (; top.parentElement; top = top.parentElement) up.push([top.parentElement, [...top.parentElement.childNodes].indexOf(top)]);
    return went.has(top) ? { up: [...up, went.get(top)] } : { up: [] };
  };
  const twin = (el) => {
    const { up, words } = held.get(el) ?? stood(el), n = up.findIndex(([parent]) => parent.isConnected);
    if (n < 0) return null;
    // `top` is the highest part that went with it. Alone, a button says nothing of whose it is: then the words around it do.
    const [parent, place] = up[n], top = n ? up[n - 1][0] : el;
    if (!n && parent.textContent !== words) return null;
    const looks = (it) => it?.outerHTML ?? it?.data, was = looks(top), same = (it) => looks(it) === was;
    let next = parent.childNodes[place];
    if (!same(next)) {
      const all = [...parent.childNodes].filter(same);
      if (all.length !== 1) return null;
      next = all[0];
    }
    for (let i = n - 1; i >= 0; i--) next = next?.childNodes[up[i][1]];
    return next ?? null;
  };
  const now = (el) => {
    while (el && !el.isConnected) {
      const next = newer.get(el) ?? twin(el);
      if (!next) break;
      if (!newer.has(el)) { newer.set(el, next); hold(next); }
      el = next;
    }
    return el;
  };

  // The guard: while an agent presses at a place, only the thing it means may feel it.
  let guard = null;
  const belongs = (el, hit) => {
    for (let at = hit; at; at = at.parentNode || at.host) if (at === el) return true;
    return hit?.closest?.("label")?.control === el;
  };
  const near = (e) => Math.abs(e.clientX - guard.x) < 2 && Math.abs(e.clientY - guard.y) < 2;
  for (const name of ["pointerdown", "mousedown", "pointerup", "mouseup", "click", "dblclick", "contextmenu"]) {
    addEventListener(name, (e) => {
      if (!guard || !e.isTrusted || !(guard.x === null || near(e))) return;
      if (name === "pointerdown" || name === "mousedown") {
        guard.landed ??= guard.el && belongs(now(guard.el), inner(e)) ? "right" : "wrong";
        guard.down = inner(e);
      }
      const its = guard.landed === "right" && belongs(now(guard.el), inner(e));
      if (name === "mouseup" && e.button === 0) guard.up = its ? "its" : "other";
      if (name === "click" && its) guard.clicked = true;
      // After a wrong start nothing of this press goes on.
      if (guard.landed !== "wrong") return;
      e.preventDefault();
      e.stopImmediatePropagation();
    }, true);
  }

  // The other guard: while an agent types, only the field it means may feel a key. A key counts from when it was sent,
  // however long the page was busy. An agent that was stopped keeps nothing from the person: the guard ends by itself.
  // The engine keeps keys in a queue of its own, and what asks for the end of the typing overtakes them there. So what was
  // sent before that end belongs to that typing, whenever it comes.
  let keys = null, past = null;
  const ends = () => {
    if (keys) past = Object.assign(keys, { until: Math.min(keys.until, performance.now()) });
    keys = null;
  };
  const LASTS = 2000, PRESSED = 300;
  const active = () => {
    let at = document.activeElement;
    while (at?.shadowRoot?.activeElement) at = at.shadowRoot.activeElement;
    return at;
  };
  // Whether a thing has the keyboard when `at` has it: itself, what holds it to be written in, or a closed part around it.
  const owns = (el, at) => {
    if (!el || !at) return false;
    if (belongs(el, at) || (at.isContentEditable && belongs(at, el))) return true;
    for (let host = el.getRootNode().host; host; host = host.getRootNode().host) if (host === at) return true;
    return false;
  };
  // A code or a card number in several short fields: the page goes on to the next one when one is full.
  const isNext = (from, to) => {
    const short = (el) => el?.maxLength > 0 && nova.what(el).field;
    if (!short(from) || !short(to) || from.value.length < from.maxLength) return false;
    const all = [...from.getRootNode().querySelectorAll("input, textarea")];
    const fields = all.filter((el) => nova.what(el).field && el.getClientRects().length);
    return fields.includes(from) && fields[fields.indexOf(from) + 1] === to;
  };
  const taken = (e) => {
    keys.strayed = true;
    keys.until = Math.min(keys.until, e.timeStamp + PRESSED);
  };
  for (const name of ["keydown", "keypress", "beforeinput", "textInput", "keyup"]) {
    addEventListener(name, (e) => {
      const its = past && e.timeStamp <= past.until ? past : keys;
      if (!its || !e.isTrusted || e.timeStamp > its.until) return;
      const at = inner(e);
      if (!its.strayed && at !== its.at && !owns(its.el, at)) {
        if (isNext(its.at, at)) its.el = at;
        else its.strayed = true;
      }
      its.at = at;
      if (its.strayed) {
        // Letting go of the last key is not worth a word.
        if (name !== "keyup") its.lost = true;
        e.preventDefault();
        e.stopImmediatePropagation();
      } else if (its === keys && e.key === "Tab") taken(e); // Only a person's.
    }, true);
  }
  // A frame can be so new that nothing guards it yet. It gets the keyboard when the typing is over.
  addEventListener("focusout", () => {
    if (keys) queueMicrotask(() => {
      const at = active();
      if (!keys || !holdsPage(at)) return;
      Object.assign(keys, { strayed: true, frame: at });
      at.blur();
    });
  }, true);
  addEventListener("pointerdown", (e) => { if (keys && !guard && e.isTrusted) taken(e); }, true);

  // The fields that kept a form from being sent, since the last press.
  let wrong = [];
  addEventListener("invalid", (e) => wrong.push(inner(e)), true);

  const words = (el) => mask(el.innerText ?? el.textContent ?? "").replace(/\s+/g, " ").trim();
  const called = (el) => {
    const name = el.getAttribute?.("aria-label") || words(el).slice(0, 40);
    return name ? `"${name}"` : `a ${el.localName}`;
  };
  // An object can also show a picture, and that is a part of this page.
  const holdsPage = (el) => /^(iframe|frame|embed)$/.test(el?.localName) || (el?.localName === "object" && !!el.contentWindow);
  // Whether a page of its own lies there. What is pressed there is felt by that one alone.
  const framed = (el, x, y) => {
    let hit = null;
    for (let root = el.getRootNode(); root; root = hit?.shadowRoot) {
      const next = root.elementFromPoint?.(x, y);
      if (!next || next === hit) break;
      hit = next;
    }
    return holdsPage(hit);
  };
  const hits = (el, x, y) => {
    for (let root = el.getRootNode(), want = el; ; want = root.host, root = want.getRootNode()) {
      const hit = root.elementFromPoint?.(x, y);
      if (!hit || !belongs(want, hit)) return hit || document.documentElement;
      if (!root.host) return null;
    }
  };

  // For a run of a routine, which only reads. The page hears nothing of what stands from here to `FIELDS`.
  // Up through the parts that a site made itself, each of which has a tree of its own.
  const over = (el) => el.parentElement ?? el.getRootNode().host ?? null;
  // Where a link leads, one in a drawing too. One that only wakes a script has no address.
  const address = (el) => {
    if (!/^(a|area)$/i.test(el.localName)) return null;
    const raw = el.getAttribute("href") ?? el.getAttribute("xlink:href");
    if (!raw?.trim() || raw.trim() === "#") return null;
    try { return new URL(raw, document.baseURI).href; } catch { return null; }
  };
  const CONTROL = `button, input, select, textarea, label, summary, [role=button], [role=switch], [role=checkbox], [role=radio],
    [role=option], [onclick], [contenteditable]:not([contenteditable=false])`;
  // It has a way of its own that is no address: it deletes, asks first, or keeps a file.
  const OWN_WAY = /^(download|formaction|(data-(turbo-|ujs-)?)(method|confirm|remote|action)|(data-)?hx-(post|put|patch|delete))$/;
  const linkOf = (el) => {
    for (let at = el; at; at = over(at)) {
      const to = address(at);
      if (to) return /^(button|switch|checkbox)$/.test(at.getAttribute("role")) || [...at.attributes].some((it) => OWN_WAY.test(it.name)) ? null : at;
      if (at.matches(CONTROL)) return null;
    }
    return null;
  };
  const isSend = (el) => /^(submit|image)$/.test(el.type) && /^(button|input)$/.test(el.localName);
  // What one sees on it beside its name: the words of a picture, and those that only the style writes.
  const styled = (el) => ["::before", "::after"].flatMap((at) =>
    [...getComputedStyle(el, at).content.matchAll(/"((?:[^"\\]|\\.)*)"|attr\(([\w-]+)/g)].map((it) => it[1] ?? el.getAttribute(it[2])));
  const besides = (el) => [el, ...everywhere("*", el), ...(el.shadowRoot ? everywhere("*", el.shadowRoot) : [])].slice(0, 200)
    .flatMap((it) => [it.getAttribute("title"), it.getAttribute("aria-label"), it.getAttribute("alt"), isSend(it) ? it.value : "",
      it.localName === "title" ? it.textContent : "", it.shadowRoot ? plain(it.shadowRoot) : "", ...styled(it)])
    .concat(words(el)).map((it) => mask((it ?? "").trim())).filter(Boolean);
  // The words of a part that nobody drew, with the address of each link.
  const plain = (root) => {
    const all = [];
    const walk = (it) => {
      if (it.nodeType === 3) return all.push(it.data.replace(/\s+/g, " "));
      if (it.nodeType !== 1 && it.nodeType !== 11) return;
      if (it.nodeType === 1 && it.matches("script, style, template, noscript, input, select, textarea")) return;
      for (const child of [...(it.shadowRoot?.childNodes ?? []), ...it.childNodes]) walk(child);
      const to = it.nodeType === 1 && address(it);
      if (to) all.push(` (${to})`);
      if (it.nodeType === 1 && it.matches("p, div, li, tr, br, section, article, summary, h1, h2, h3, h4, h5, h6, dt, dd")) all.push("\n");
    };
    walk(root);
    return mask(all.join("")).split("\n").map((it) => it.trim()).filter(Boolean).join("\n").slice(0, 20_000);
  };
  // What a run unfolded. It is as folded as before, and only the run reads it.
  const unfolded = new Set();
  const folds = (el) => {
    for (let at = el; at; at = over(at)) {
      if (at.localName === "summary" && at.parentElement?.localName === "details") return [at.parentElement];
      if (at.localName === "details") return [at];
      if (at.matches("[role=tab], [aria-expanded]")) {
        const ids = (at.getAttribute("aria-controls") ?? "").split(/\s+/).filter(Boolean);
        return ids.map((id) => at.getRootNode().getElementById?.(id)).filter(Boolean);
      }
      if (address(at) || at.matches(CONTROL)) return [];
    }
    return [];
  };
  let seeks = null;
  // What a form hands over beside the words. A page hears it when a `FormData` is made of its form, so this reads the fields.
  const goesAlong = (it) => it.name && /^(input|select|textarea)$/.test(it.localName) && !/^(button|submit|reset|image|file)$/.test(it.type) && !it.matches(":disabled");

  const FIELDS = "input:not([type=hidden], [type=button], [type=submit], [type=reset], [type=image]), textarea, select";
  const titled = (el) => {
    const parts = [...(el.labels?.[0]?.childNodes ?? [])].filter((n) => !n.contains(el)).map((n) => n.textContent);
    const name = el.getAttribute("aria-label") || parts.join(" ").trim() || el.placeholder || el.name || el.localName;
    return mask(name).replace(/\s+/g, " ").trim().slice(0, 60);
  };

  // Which of several things of one name stands in the row with some words. A press on the wrong one cannot be taken back,
  // so what is not clearly one row is none.
  let rows = [];
  const bare = (text) => text.toLowerCase().match(/[\p{L}\p{N}]+/gu) ?? [];
  const shown = new Map(), says = new Map();
  const forget = () => { rows = []; shown.clear(); says.clear(); };
  // Words for screen readers only are one dot large.
  const canBeSeen = (el) => {
    if (!shown.has(el)) {
      const large = [...el.getClientRects()].some((r) => r.width > 1 && r.height > 1);
      const seen = !!large && getComputedStyle(el).visibility === "visible" && el.checkVisibility?.({ opacityProperty: true }) !== false;
      shown.set(el, seen);
    }
    return shown.get(el);
  };
  const texts = (el) => {
    const all = document.createTreeWalker(el, NodeFilter.SHOW_TEXT), found = [];
    while (all.nextNode()) {
      const { data, parentElement } = all.currentNode;
      if (data.trim() && parentElement && canBeSeen(parentElement)) found.push(all.currentNode);
    }
    return found;
  };
  const saying = (el) => {
    if (!says.has(el)) says.set(el, new Set(bare(mask(texts(el).map((t) => t.data).join(" ")))));
    return says.get(el);
  };
  const around = (el, wanted) => {
    for (let at = el; at; at = at.parentNode || at.host) {
      if (at.nodeType === 1 && wanted.every((word) => saying(at).has(word))) return at;
    }
    return null;
  };
  const oneLine = (el, room, wanted) => {
    const own = el.getBoundingClientRect(), middle = document.createRange();
    const beside = texts(room).filter((text) => {
      middle.selectNodeContents(text);
      return [...middle.getClientRects()].some((r) => Math.min(r.bottom, own.bottom) - Math.max(r.top, own.top) > r.height / 2);
    });
    const line = new Set(bare(mask(beside.map((t) => t.data).join(" "))));
    return wanted.every((word) => line.has(word));
  };
  const isRow = (el, room, wanted) => {
    const line = el.closest("tr, [role=row]");
    if (line && !line.contains(room)) return false;
    const item = el.closest("tr, [role=row], li, article, [role=listitem], [role=article], [role=option], [role=treeitem]");
    if ((item && item === line) || room === el) return true;
    // The part of the row in which the thing stands has words of its own: then it may be a row itself.
    let part = el;
    while (part.parentElement && part.parentElement !== room) part = part.parentElement;
    const own = texts(part).some((t) => !el.contains(t) && !t.parentElement.closest("button, [role=button]"));
    // The buttons of a row can be a list of their own.
    if (item?.contains(room)) return !own || oneLine(el, room, wanted);
    const alike = (o) => o !== room && o.localName === room.localName && o.className === room.className &&
      [...o.querySelectorAll(el.localName)].some((other) => words(other) === words(el));
    return !own && (oneLine(el, room, wanted) || [...(room.parentElement?.children ?? [])].some(alike));
  };

  // On a button with room the pointer rests right of its words, so that one can still read what is pressed.
  const besideWords = (el, room) => {
    if (!el.matches("button, [role=button]")) return [];
    const all = document.createTreeWalker(el, NodeFilter.SHOW_TEXT), part = document.createRange();
    let end = 0;
    while (all.nextNode()) {
      if (!all.currentNode.data.trim()) continue;
      part.selectNodeContents(all.currentNode);
      for (const r of part.getClientRects()) if (r.width > 1) end = Math.max(end, r.right);
    }
    const at = (end + 8 - room.left) / room.width;
    return end && at > 0.5 && (1 - at) * room.width > 8 ? [[at, 0.5]] : [];
  };

  // What an agent reads goes by where somebody sees it, and nobody waits for that. The person's hand ends it, and so does
  // the agent's next step.
  let reads = null, moved = false;
  // What scrolls there: a column of its own, or the page.
  const page = () => document.scrollingElement || document.documentElement;
  const scrolls = (el) => {
    while (el && !(el.scrollHeight > el.clientHeight + 1 && /auto|scroll/.test(getComputedStyle(el).overflowY))) {
      el = el.parentElement;
    }
    return el ?? page();
  };
  const rolls = (el, top, left) => el.scrollTo({ top, left, behavior: "instant" });
  // A screen that sleeps draws nothing.
  const drawn = (most) => new Promise((next) => { requestAnimationFrame(next); setTimeout(next, most); });
  const goesBy = async (it) => {
    for (let part = 0; part < 1; await drawn(50)) {
      if (reads !== it) return;
      if (Math.abs(it.el.scrollTop - it.at) > 2) return void (reads = null);
      part = Math.min(1, (performance.now() - it.began) / it.lasts);
      rolls(it.el, it.start + (it.to - it.start) * part * part * (3 - 2 * part));
      it.at = it.el.scrollTop;
    }
  };
  for (const kind of ["wheel", "touchstart", "pointerdown", "keydown"]) {
    addEventListener(kind, (e) => { if (e.isTrusted) (reads = null, moved = true); }, { capture: true, passive: true });
  }

  globalThis.nova = {
    // Where one stands on the page, and in the column of it that lies in the middle of the window, if that scrolls by itself.
    place() {
      const el = scrolls(document.elementFromPoint(innerWidth / 2, innerHeight / 2)), path = [];
      for (let it = el === page() ? null : el; it?.parentElement; it = it.parentElement) path.unshift([...it.parentElement.children].indexOf(it));
      return { down: page().scrollTop, across: page().scrollLeft, path, top: el.scrollTop, left: el.scrollLeft };
    },
    // Back to there. The words of many a page come after it, so it goes on until they are there or a hand moves the page.
    // The window shows what the page looked like until it stands there again, or for a second after its first words. One that
    // has none after four seconds is empty.
    async returns({ down, across, path, top, left: side }) {
      let drew = 0;
      const drawn = () => { if (drew !== Infinity) globalThis.novaTyped?.("drawn"); drew = Infinity; };
      const drawing = () => performance.getEntriesByName("first-contentful-paint").length;
      const sees = (el, { top, bottom, width } = el.getBoundingClientRect()) => width && bottom > 0 && top < innerHeight;
      const lacks = () => [...document.images].some((it) => !it.complete && sees(it));
      if (moved) return drawn();
      const it = reads = {}, to = [[page, down, across]];
      if (path.length) to.push([() => path.reduce((el, n) => el?.children[n], document.documentElement), top, side]);
      const began = performance.now();
      for (const end = began + 10000; reads === it && performance.now() < end; await new Promise((next) => setTimeout(next, 100))) {
        const off = (now, then) => then > 0 && Math.abs((now ?? 0) - then) > 1;
        const left = to.filter(([el, top, side]) => off(el()?.scrollTop, top) || off(el()?.scrollLeft, side));
        if (!drew && drawing()) drew = performance.now();
        if (drew ? !left.length && !lacks() || performance.now() - drew > 1000 : performance.now() - began > 4000) drawn();
        if (!left.length && drew === Infinity) break;
        for (const [el, top, side] of left) if (el()) rolls(el(), top, side);
      }
      drawn();
      if (reads === it) reads = null;
    },
    // Whether something that a hand wrote stands there still, also in a part that the site has put aside.
    unsaved() {
      for (const el of touched) if (left(el)) return true;
      touched.clear();
      return typed = false;
    },
    // `all`: what is read, or null for the whole page.
    follows(all, seen) {
      if (!seen || window !== top || matchMedia("(prefers-reduced-motion: reduce)").matches) return all;
      const room = all?.at(-1)?.getBoundingClientRect();
      if (all && !room?.height) return all;
      const el = scrolls(all ? all.at(-1) : document.elementFromPoint(innerWidth / 2, innerHeight / 2));
      const start = el.scrollTop, high = el.clientHeight;
      const y = room ? room.top - (el === page() ? 0 : el.getBoundingClientRect().top) : Infinity;
      if (y >= 0 && y + room?.height <= high) return all;
      const to = Math.max(0, Math.min(el.scrollHeight - high, start + y - high / 3));
      if (Math.abs(to - start) < 2) return all;
      const lasts = Math.min(4000, Math.max(300, (Math.abs(to - start) / high) * 800));
      if (reads?.el !== el) reads = null;
      goesBy(reads = { el, from: reads?.from ?? start, start, at: start, to, lasts, began: performance.now() });
      return all;
    },
    // `back`: the step goes by what stands in the window, so that is what stood there before.
    async stays(back) {
      const it = reads;
      reads = null;
      if (!back || !it || it.at === it.from) return;
      await goesBy(reads = { ...it, start: it.at, to: it.from, lasts: 250, began: performance.now() });
      reads = null;
    },
    // `alone`: only where nothing else stands.
    secrets: (more) => { follows(); return { all: secrets(more), alone: [...secret].filter(([el, s]) => s && isAlone(el, s)).map(([, s]) => s) }; },
    now,
    cover,
    // Whether one signs in here: also where only the name is asked for, and where the field is not in sight yet. Else
    // where this is, for the address can say it as well.
    // Whether the keyboard is in a part that the site cannot see into: the frame of an extension, or what holds it.
    keysElsewhere() {
      const at = active();
      if (!at || at === document.body || at === document.documentElement) return false;
      if (/^i?frame$/.test(at.localName)) return /^[a-z]+-extension:/.test(at.src);
      return at.tabIndex < 0 && !at.hasAttribute("tabindex") && !at.isContentEditable;
    },
    // Whether it wants a code that was sent, for which it can have a name that no browser knows.
    asksCode: () => everywhere("input").some((el) => !el.disabled && isTyped(el) && isSeen(el) && (/one-time-code/.test(el.autocomplete || "") ||
      !isCard(el) && (isCode(el) || calls(el, /^code$|(confirmation|login|signin|access|digit|enter(the|your)?)code$/) &&
      !calls(el, /promo|coupon|gift|discount|voucher|zip|post|country|area|referral|(product|item|article|model|serial|order|booking|tracking|invit(e|ation)|class|course|partner|bank|sort|tax)code/)))),
    asksIn: () => everywhere("input").some((el) =>
      el.type === "password" || (secret.has(el) && !isCard(el)) || /username|password|one-time-code|webauthn/.test(el.autocomplete || "")) || location.href,
    isSecret,
    splits,
    words,
    // Whether it is still there. From now on the hand follows it.
    keeps: (el) => { if (el.isConnected) hold(el); return el.isConnected; },
    arm: (el, x, y) => { guard = { el, x, y, landed: null }; ends(); wrong = []; },
    // `last`: nobody asks once more. Until then it goes on watching for a press that has not come.
    landed: (last) => {
      if (!last && guard && !guard.landed) return "none";
      const it = guard, was = it?.landed ?? "none";
      guard = null;
      // It went from under the pointer between down and up, so nobody clicked it. A menu that opened over it is no such thing.
      const under = (r) => it.x >= r.left && it.x <= r.right && it.y >= r.top && it.y <= r.bottom;
      if (was === "right" && it.up === "other" && !it.clicked && it.down.isConnected && ![...now(it.el).getClientRects()].some(under)) return "missed";
      if (was !== "right" || !it.up || it.clicked || it.down.isConnected) return was;
      // The page drew it anew under the press, and then a browser clicks nobody. Where the very same lies there, it is its.
      const el = now(it.el);
      if (it.up !== "its" || !el.isConnected) return "lost";
      el.click();
      return was;
    },

    // Typing begins, goes on and ends. False: the keyboard is elsewhere, or letters were lost because it was. In the other frames nothing may feel a key.
    types(el) {
      ends();
      keys = { el, at: el && active(), strayed: false, until: performance.now() + LASTS };
      if (!el || owns(el, keys.at)) return true;
      keys = null;
      return false;
    },
    typesOn() {
      if (!keys || keys.strayed) return false;
      keys.until = performance.now() + LASTS;
      return true;
    },
    typed: () => {
      const was = keys;
      ends();
      // Nothing guards the new frame, so it waits until the last keys have come.
      if (was?.frame) setTimeout(() => { if (past === was && !keys && !guard && active() === document.body) was.frame.focus(); }, PRESSED);
      return !was?.lost;
    },

    // Where to press an element right now, or why not. `touch`: it must also be on top and switched on.
    spot(el, touch) {
      el = now(el);
      if (!el.isConnected) return { gone: true };
      hold(el);
      if (el.nodeType !== 1) el = el.parentElement;
      if (touch && (el.matches(":disabled") || el.closest("[aria-disabled=true]"))) return { why: "it is switched off" };
      let room = [...el.getClientRects()].find((r) => r.width > 0 && r.height > 0);
      if (!room) return { why: "it cannot be seen" };
      if (getComputedStyle(el).visibility !== "visible") return { why: "it cannot be seen" };
      const inside = (r) => r.top + r.height / 2 >= 0 && r.top + r.height / 2 <= innerHeight &&
        r.left + r.width / 2 >= 0 && r.left + r.width / 2 <= innerWidth;
      if (!inside(room) || (touch && hits(el, room.left + room.width / 2, room.top + room.height / 2))) {
        el.scrollIntoViewIfNeeded ? el.scrollIntoViewIfNeeded(true) : el.scrollIntoView({ block: "center", behavior: "instant" });
        room = [...el.getClientRects()].find((r) => r.width > 0 && r.height > 0) || room;
      }
      const place = { x: room.left, y: room.top, w: room.width, h: room.height };
      let over = null, frame = null;
      for (const [dx, dy] of touch ? [...besideWords(el, room), [0.5, 0.5], [0.2, 0.5], [0.8, 0.5], [0.5, 0.2], [0.5, 0.8]] : [[0.5, 0.5]]) {
        const x = room.left + room.width * dx, y = room.top + room.height * dy;
        const other = touch && hits(el, x, y);
        if (!other) {
          if (!touch || !framed(el, x, y)) return { x, y, place };
          frame ??= { x, y, place, framed: true };
        }
        over ??= other;
      }
      if (frame) return frame;
      return { why: `${called(over)} lies over it` };
    },

    // Whether it stays where it is while the page draws two more pictures.
    async still(el) {
      const from = now(el).getBoundingClientRect(), began = performance.now();
      // In a window that is folded away no picture ever comes. Two that come late lie a moment apart and show nothing.
      for (let n = 0; n < 2 || performance.now() - began < 50; n++) {
        await drawn(250);
        // Each is held against the first, by a tenth of a point: one that turns round is back where it was.
        const at = now(el).getBoundingClientRect();
        if (Math.hypot(at.x - from.x, at.y - from.y) > 0.1) return false;
      }
      return true;
    },

    // Waits a moment for what the last step brings: until no new parts came for a while. Words that count or tick are none.
    rests: () => new Promise((done) => {
      const over = () => { watch.disconnect(); done(true); };
      let quiet = setTimeout(over, 150);
      const watch = new MutationObserver((all) => {
        if (![...all].some((m) => [...m.addedNodes].some((n) => n.nodeType === 1))) return;
        clearTimeout(quiet);
        quiet = setTimeout(over, 150);
      });
      watch.observe(document, { subtree: true, childList: true });
      setTimeout(over, 1000);
    }),

    // Carries a thing to a place as the browser's own drag does. That one takes the real pointer of the computer, so the page
    // is told of one that has none. Null: this thing is not carried that way.
    async carries(el, x, y) {
      const it = (now(el).nodeType === 1 ? now(el) : now(el).parentElement)?.closest("[draggable=true]"), data = new DataTransfer();
      // True when the page took it into its own hands.
      const tell = (to, kind) => !to.dispatchEvent(new DragEvent(kind, { bubbles: true, cancelable: true, composed: true, dataTransfer: data, clientX: x, clientY: y }));
      if (!it || tell(it, "dragstart")) return null;
      await drawn(50);
      const to = document.elementFromPoint(x, y);
      if (to) tell(to, "dragenter");
      await drawn(50);
      const takes = to && tell(to, "dragover");
      if (takes) tell(to, "drop");
      tell(it, "dragend");
      return takes;
    },

    // What lies over a frame at a place, in words, or nothing.
    over(el, x, y) {
      const other = hits(el, x, y);
      return other ? called(other) : null;
    },

    // The corner of a frame's inside, in the page around it.
    corner(el) {
      const r = el.getBoundingClientRect(), s = getComputedStyle(el);
      const grow = el.offsetWidth ? r.width / el.offsetWidth : 1;
      return {
        x: r.left + (el.clientLeft + parseFloat(s.paddingLeft)) * grow,
        y: r.top + (el.clientTop + parseFloat(s.paddingTop)) * grow,
        grow,
      };
    },

    what(el) {
      el = now(el);
      const kind = el.localName === "input" ? el.type : el.localName;
      const field = el.isContentEditable || kind === "textarea" ||
        (el.localName === "input" && !/^(button|submit|reset|checkbox|radio|file|image|range|color|hidden)$/.test(kind));
      return { kind, field, set: /^(date|time|month|week|datetime-local|color|range)$/.test(kind), many: !!el.multiple };
    },
    focused: (el) => owns(el, active()),
    value(el) {
      if (isSecret(el)) return el.value ? "(hidden)" : "";
      if (el.localName === "select") return [...el.selectedOptions].map((o) => o.label).join(", ");
      if (el.type === "checkbox" || el.type === "radio") return el.checked ? "on" : "off";
      if ("value" in el && el.localName !== "button" && el.localName !== "li") return String(el.value);
      return el.innerText ?? el.textContent ?? "";
    },
    set(el, value) {
      const own = Object.getOwnPropertyDescriptor(Object.getPrototypeOf(el), "value");
      own.set.call(el, value);
      touched.add(el);
      for (const name of ["input", "change"]) el.dispatchEvent(new Event(name, { bubbles: true, composed: true }));
      return el.value;
    },
    choose(el, wanted) {
      const all = [...el.options], plain = (s) => s.replace(/\s+/g, " ").trim().toLowerCase();
      const found = wanted.map((w) => all.find((o) => plain(o.label) === plain(w)) || all.find((o) => o.value === w));
      const missing = found.findIndex((o) => !o);
      if (missing >= 0) {
        return { why: `there is no "${wanted[missing]}" in it, only ${all.slice(0, 30).map((o) => `"${o.label.trim()}"`).join(", ")}` };
      }
      if (found.some((o) => o.disabled)) return { why: "that choice is switched off" };
      for (const o of all) o.selected = found.includes(o);
      touched.add(el);
      for (const name of ["input", "change"]) el.dispatchEvent(new Event(name, { bubbles: true }));
      return { ok: true };
    },

    // What scrolls below a point: how far down it is, how long it is, and what can be seen of it.
    scroller(x, y) {
      const el = scrolls(document.elementFromPoint(x, y));
      return [Math.round(el.scrollTop), el.scrollHeight, el.clientHeight];
    },
    // `among` for each thing of the name, then `beside` says at one stroke which stand in the row with the words now.
    among(el, first) {
      // One that was cut off in the middle leaves nothing behind.
      if (first) forget();
      rows.push(el);
    },
    beside(wanted) {
      const words = bare(wanted), those = rows.map(now);
      forget();
      // The page was drawn anew in the middle of it, and not as it was.
      if (!those.every((el) => el?.isConnected)) return null;
      const all = those.map((it) => {
        const el = it.nodeType === 1 ? it : it.parentElement, room = around(el, words);
        return [el, room, !!room && isRow(el, room, words)];
      });
      forget();
      const closer = (room) => all.some(([, other]) => other && other !== room && room.contains(other));
      return all.flatMap(([, room, row], n) => (row && !closer(room) ? [n] : []));
    },
    // The smallest thing that can be seen and holds these words.
    holds(wanted) {
      const all = known(), plain = (s) => mask(s, all).replace(/\s+/g, " ").trim().toLowerCase(), want = plain(wanted);
      const has = (el) => el.getClientRects().length > 0 && plain(el.innerText ?? "").includes(want);
      let at = document.body;
      if (!at || !want || !has(at)) return [];
      for (let next; (next = [...at.children].find(has)); ) at = next;
      return [at];
    },
    // Whether these words stand nowhere outside of `el`, in whatever letters. What only listens has no name for the engine.
    alone(el, wanted) {
      const plain = (it) => (it ?? "").replace(/\s+/g, " ").trim().toLowerCase(), want = plain(wanted);
      const says = (it) => [...it.childNodes].some((n) => n.nodeType === 3 && plain(n.data) === want) ||
        ["aria-label", "title", "alt", "value", "placeholder"].some((name) => it.hasAttribute(name) && plain(it.getAttribute(name)) === want);
      return !everywhere("*").some((it) => !el?.contains(it) && !SILENT.test(it.localName) && says(it));
    },
    // A path can ask how the value of a field begins, so the secret ones have none meanwhile. Where a site wrote one into any
    // other attribute a path that asks for an attribute finds nothing: else it could be found letter by letter.
    css(path, more) {
      secrets(more);
      const held = [...secret.keys()].filter((el) => el.hasAttribute("value")).map((el) => [el, el.getAttribute("value")]);
      for (const [el] of held) el.removeAttribute("value");
      try {
        const found = [...document.querySelectorAll(path)], all = path.includes("[") ? known().filter((s) => s.length >= 4).map(lower) : [];
        const tells = (el) => [...el.attributes].some((it) => all.some((s) => lower(it.value).includes(s)));
        return all.length && [...document.querySelectorAll("*")].some(tells) ? [] : found;
      } finally {
        for (const [el, value] of held) el.setAttribute("value", value);
      }
    },
    // A secret stands in the words of the page or in a field for something else, where a picture would show it.
    stands() {
      const all = known().filter((s) => s.length >= 4).map(lower), has = (text) => all.some((s) => lower(text).includes(s));
      const long = apart(), spread = (text) => long.some((s) => tight(text).includes(s));
      // One that came or got its number since they were covered stands there as it is.
      return [...secret.keys()].some((el) => el.value && el.isConnected && !isCovered(el)) || all.length > 0 &&
        (has(document.body?.innerText ?? "") || spread(document.body?.innerText ?? "") ||
        [...document.querySelectorAll(FIELDS)].some((el) => !secret.has(el) && has(String(el.value))) ||
        spread(everywhere("input").filter((el) => !secret.has(el) && isTyped(el)).map((el) => el.value).join("")));
    },
    // Comes back when something changed since `seen`, a number that it gave before. `all`: also for what goes on by itself.
    stirs: (seen, all) => {
      watches();
      hears?.();
      if (stirred !== seen) return stirred;
      if (all && goesOn()) return ++stirred;
      return new Promise((done) => { hears = () => { hears = null; done(stirred); }; });
    },
    // What a person wrote into the fields for secrets goes before an agent comes. False: the page put it back. `name`: and as
    // whom Nova tried to sign in, wherever that stands in a field.
    wipe(name) {
      // And what Nova was about to write there is for nobody any more.
      nova.turn = 0;
      press = null;
      for (const el of persons) {
        for (const s of secrets()) before.add(s);
        if (el.value) nova.set(el, "");
        secret.set(el, "");
      }
      if (name) for (const el of everywhere("input")) if (isName(el) && el.value === name) nova.set(el, "");
      return [...persons].every((el) => !el.value || !el.isConnected);
    },
    // For the person's press in Nova's window, and only at this site.
    made: (origin) => (makes() && location.origin === origin ? made() : null),
    fill(origin, name, words) {
      if (window !== top || location.origin !== origin) return "elsewhere";
      const pass = fields().find(asksWords), first = whose(pass);
      if (!pass && !first) return "none";
      if (first && !first.readOnly) nova.set(first, name);
      if (pass) {
        nova.set(pass, words);
        secret.set(pass, words);
        persons.add(pass);
      }
      (pass || first).focus();
      return "done";
    },
    // Where the form goes that one signs in with here. Nothing is written yet. `to` is empty where the site sends it by a
    // script of its own, and that one is no stranger to what stands in its fields.
    door(origin, sure) {
      if (window !== top || location.origin !== origin) return { why: "elsewhere" };
      const all = fields().filter(asksWords), at = all[0] ?? whose();
      if (!at) return { why: "none" };
      // Who chooses a new password or writes one twice does more than sign in.
      if (all.length > 1 || /new-password/.test(at.autocomplete || "")) return { why: "more" };
      return { words: !!all.length, to: goals(at, sure) };
    },
    // Writes them there and sends it, once the page is there and its scripts had a moment to listen. What was looked at before
    // is looked at again, here and when it goes. Nova hears each step: see `Page::enters_says`.
    enters(origin, to, sure, turn, name, words) {
      let changed = performance.now();
      const eye = new MutationObserver(() => { changed = performance.now(); }), begun = changed;
      eye.observe(document, { subtree: true, childList: true, attributes: true });
      const says = (enters) => signs({ enters, turn });
      const stops = (why) => { eye.disconnect(); if (nova.turn === turn) says(why); };
      nova.turn = turn;
      const rests = (loaded = null) => {
        if (nova.turn !== turn) return eye.disconnect();
        const now = performance.now();
        loaded ??= document.readyState === "complete" ? now : null;
        // A page with a clock in it never rests.
        const does = loaded !== null && (now - loaded > 100 && now - changed > 300 || now - loaded > 3000);
        if (!does && now - begun < 10000) return setTimeout(rests, 50, loaded);
        eye.disconnect();
        writes(does);
      };
      const writes = (listens) => {
        const door = nova.door(origin, sure);
        if (door.why || !same(door.to, to)) return stops(door.why ?? "elsewhere");
        const pass = fields().find(asksWords), first = whose(pass), at = pass || first;
        if (first && !first.readOnly && first.value !== name) nova.set(first, name);
        if (pass) {
          nova.set(pass, words);
          secret.set(pass, words);
          persons.add(pass);
          hide();
        }
        const end = performance.now() + 2000;
        // Many a site lets its button go only after it saw what was written.
        const goes = () => {
          if (nova.turn !== turn) return;
          if (!at.isConnected || location.origin !== origin || pass && pass.value !== words) return stops("press");
          if (!same(goals(at, sure), to)) {
            if (pass) nova.set(pass, "");
            return stops("elsewhere");
          }
          const button = sender(at, sure);
          if (button?.disabled && performance.now() < end) return setTimeout(goes, 50);
          // Where there is no button at all the key for it is the way.
          if (!listens || (button ? button.disabled : buttons(at).length)) return stops("press");
          tried = { at, is: at.value, wrong: isWrong(at), about: about(at), alarms: alarms() };
          says(pass ? "words" : "name");
          press = { at, to, sure, stops };
          removeEventListener("submit", sends);
          addEventListener("submit", sends);
          if (button) button.click();
          else if (at.form) at.form.requestSubmit();
          else for (const type of ["keydown", "keypress", "keyup"]) {
            at.dispatchEvent(new KeyboardEvent(type, { key: "Enter", code: "Enter", keyCode: 13, which: 13, bubbles: true, cancelable: true, composed: true }));
          }
          // It wants something more first, which is the person's to say.
          if (at.form?.matches(":invalid") && !at.form.noValidate && (!button || isSent(button))) stops("press");
        };
        setTimeout(goes, 50);
      };
      rests();
      return true;
    },
    // Whether anything beside the form is other than before it was sent. Else nobody answered yet.
    answered: () => !!tried && (!tried.at.isConnected || about(tried.at) !== tried.about),
    // What stands in the way after that. `no`: the site says that something about it is wrong.
    asks() {
      if (nova.asksCode()) return "code";
      if (isRobot()) return "robot";
      if (tried?.at.isConnected && isSeen(tried.at) && (isWrong(tried.at) && !tried.wrong || tried.at.value !== tried.is || alarms() && alarms() !== tried.alarms)) return "no";
      return fields().some(asksWords) ? "words" : "";
    },
    text: () => [document.body?.innerText ?? "", ...[...unfolded].filter((it) => it.isConnected).map(plain)].join("\n").trimEnd(),
    unfolded: (el) => [...unfolded].filter((it) => el.contains(it)).map((it) => "\n" + plain(it)).join(""),
    // Where a press on it leads, for who does not press: an address, or words that lie folded there.
    leads(el) {
      if (el.nodeType !== 1) el = el.parentElement;
      const parts = folds(el), folded = parts.map(plain).filter(Boolean).join("\n");
      if (folded) { parts.forEach((it) => unfolded.add(it)); return { folded }; }
      if (seeks && isSend(el) && el.form === seeks.form && !["formaction", "formmethod", "name"].some((it) => el.hasAttribute(it))) return { finds: true };
      const link = linkOf(el);
      return link ? { to: address(link), says: besides(link) } : {};
    },
    // The address that this search opens for these words, and the same without them. Nothing is written into it.
    finds(el, wanted) {
      const form = el.form, fields = form ? [...form.elements].filter((it) => nova.what(it).field || /^(checkbox|radio|file)$/.test(it.type)) : [];
      const label = [el.getAttribute("aria-label"), el.placeholder, ...[...(el.labels ?? [])].map((it) => it.textContent)].join(" ");
      const looks = el.type === "search" || el.closest?.("search, [role=search]") || el.getAttribute("role") === "searchbox" ||
        /^(q|s|p|wd|query|search|keywords?|terms?)$/i.test(el.name ?? "") || /search|find|such|recherch|busc|cerc|zoek|pesquis/i.test(label);
      if (!form || fields.length !== 1 || fields[0] !== el || el.localName !== "input" || !/^(text|search)$/.test(el.type) || !el.name || !looks) return {};
      if ((form.getAttribute("method") ?? "get").trim().toLowerCase() !== "get") return {};
      const to = new URL(form.getAttribute("action") || location.href, document.baseURI), kept = [...form.elements].filter((it) => goesAlong(it) && it.name !== el.name).map((it) => [it.name, it.value]);
      if (to.origin !== location.origin) return {};
      const by = (more) => { to.search = new URLSearchParams([...kept, ...more]); to.hash = ""; return to.href; };
      const says = [label, ...[...form.elements].filter(isSend).flatMap(besides)].filter((it) => it.trim());
      seeks = { form };
      return { bare: by([]), to: by([[el.name, wanted]]), says };
    },
    // Of the whole page, for a run that reads a list and opens one after the other.
    links: () => [...new Set([...document.links].map(address).filter(Boolean))].slice(0, 5000),
    rolls(x, y, way) {
      scrolls(document.elementFromPoint(x, y)).scrollBy({ top: way, behavior: "instant" });
      return true;
    },
    // What the page says of itself, and its words without what stands around them, for whoever names it as a source.
    source() {
      const one = (path) => document.querySelector(path), about = [];
      const holds = (it) => { if (Array.isArray(it)) it.forEach(holds); else if (it && typeof it === "object") { about.push(it); holds(it["@graph"]); } };
      for (const it of document.querySelectorAll('script[type="application/ld+json"]')) try { holds(JSON.parse(it.textContent)); } catch { /* Many are not right. */ }
      const meta = (name) => one(`meta[property="${name}"], meta[name="${name}" i], meta[itemprop="${name}"]`)?.content?.trim();
      const says = (name) => about.map((it) => it[name]).find((it) => typeof it === "string");
      const times = document.querySelectorAll("time[datetime]"), articles = document.querySelectorAll("article");
      // A part that costs something and is not there.
      const shut = (path) => { try { return ![...document.querySelectorAll(path)].some(isSeen); } catch { return false; } };
      const costs = (it) => /^false$/i.test(it.isAccessibleForFree) && [it.hasPart ?? []].flat().some((part) => typeof part?.cssSelector === "string" && shut(part.cssSelector));
      const main = one("main, [role=main]") ?? (articles.length === 1 ? articles[0] : document.body);
      return {
        dated: meta("article:modified_time") || says("dateModified") || meta("article:published_time") || says("datePublished") || meta("dateModified") || meta("datePublished")
          || meta("dcterms.modified") || meta("dc.date") || meta("date") || (times.length === 1 ? times[0].dateTime : ""),
        first: one("link[rel=canonical]")?.href ?? "",
        costs: about.some(costs),
        asksIn: nova.asksIn() === true,
        password: everywhere("input").some((el) => el.type === "password" && isSeen(el)),
        text: (main?.innerText ?? "").slice(0, 400_000),
      };
    },
    // The words of a page do not hold what stands in its fields.
    fields: () => [...document.querySelectorAll(FIELDS)].filter((el) => el.getClientRects().length).slice(0, 100)
      .map((el) => `\n${titled(el)}: ${nova.value(el)}${el.matches(":invalid") ? " (not right yet)" : ""}`.replace("  (", " ("))
      .join(""),
    refused(el) {
      const button = el.closest?.("button, input");
      if (button?.type !== "submit" || !button.form) return "";
      return wrong.filter((field) => field.form === button.form).map(titled).join(", ");
    },
  };
})();
