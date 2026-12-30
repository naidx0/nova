// The kit of a small page. It runs first in its frame, says to the page around it how high all is, and draws what the agent
// named only by a class or an attribute. It has no way out that the page does not have.
{
    // Only a press by the person lets the page say something. What stands for one goes on a line of its own, whose other end the
    // page around it gets here, before anything that the agent wrote is there. Nothing of that can reach this end.
    const above = parent, tells = (it) => above.postMessage(it, '*');
    const { port1, port2 } = new MessageChannel(), asks = port1.postMessage.bind(port1);
    above.postMessage(0, '*', [port2]);
    const pressed = (at) => { if (at.isTrusted) asks({ press: 1 }); };
    for (const it of ['pointerdown', 'keydown', 'click']) addEventListener(it, pressed, true);
    document.currentScript.remove();
    const root = document.documentElement, all = (at, what) => at.querySelectorAll(what);
    const make = (what, name, words) => {
        const it = document.createElement(what);
        if (name) it.className = name;
        if (words !== undefined) it.textContent = words;
        return it;
    };
    let data, hears = [];
    globalThis.nova = Object.freeze({
        say: (words) => asks({ say: String(words) }),
        // Called with what the file of the page says, now and whenever it changes. Not while there is no such file.
        data: (does) => {
            if (typeof does !== 'function') return data;
            hears.push(does);
            if (data !== undefined && data !== null) does(data);
        },
    });

    // What stands for no number is a gap. Any other word is one that nobody can draw.
    const GAP = /^(?:[-–—−]|n\/?a)?$/i, gap = (it) => it === undefined || it === null || GAP.test(String(it).trim());
    const MANY = { k: 1e3, K: 1e3, M: 1e6, bn: 1e9 };
    const SIZES = { B: 1, KB: 1e3, kB: 1e3, MB: 1e6, GB: 1e9, TB: 1e12 }, TIMES = { ms: 1e-3, s: 1, sec: 1, min: 60, h: 3600 };
    // "1,240", "€1.2k", "(50)", "12,5 %": its digits as they stand, what they are taken by, and of what they are. Or nothing.
    const cell = (it) => {
        if (typeof it === 'number') return Number.isFinite(it) ? { is: it, of: '' } : null;
        let words = String(it).replace(/\s+/g, ' ').trim(), by = 1;
        if (/^\(.*\)$/.test(words)) [words, by] = [words.slice(1, -1).trim(), -1];
        const found = /^([+−–-]?) ?([A-Z]{0,2}\p{Sc}|[A-Z]{3}(?=[ \d+−–-]))? ?([+−–-]?) ?(\d(?:[\d.,'’ ]*\d)?|[.,]\d+) ?([\p{L}\p{Sc}%‰°²³/. ]{0,16})$/u.exec(words);
        if (!found || found[1] && found[3]) return null;
        if (/[−–-]/.test(found[1] + found[3])) by = -by;
        const [, many, rest] = /^(k|K|M|bn)?(?!\p{L}) ?(.*)$/u.exec(found[5]) ?? [, , found[5]];
        const unit = rest.trim(), known = Object.hasOwn(SIZES, unit) ? [SIZES, 'size'] : Object.hasOwn(TIMES, unit) ? [TIMES, 'time'] : null;
        by *= (many ? MANY[many] : 1) * (known ? known[0][unit] : 1);
        return { digits: found[4], by, of: (found[2] ?? '') + (known ? known[1] : unit) };
    };
    // Which sign is the decimal one, found for all of them together. Nothing: it cannot be known.
    const point = (all) => {
        const tens = new Set(), parts = new Set();
        let either = '', plain = false;
        for (const it of all) {
            const signs = it.replace(/[^.,]/g, ''), last = signs.at(-1), [before, after] = it.split(last);
            if (!last) plain ||= /[1-9]/.test(it);
            else if (signs.includes('.') && signs.includes(',')) { tens.add(last); parts.add(signs[0]); if (it.split(last).length > 2) return null; }
            else if (signs.length > 1) parts.add(last);
            else if (after.length !== 3 || !/^[1-9]\d{0,2}$/.test(before)) tens.add(last);
            else either += last;
        }
        if (tens.size > 1 || parts.size > 1 || [...tens].some((it) => parts.has(it))) return null;
        if (tens.size) return [...tens][0];
        if (parts.size) return parts.has('.') ? ',' : '.';
        // "1.250" beside "900" is either of two numbers. "1,250" is one.
        return either.includes('.') && (plain || either.includes(',')) ? null : '.';
    };
    // The numbers of one chart, with NaN for a gap, or nothing when they are not of one kind.
    const numbers = (all) => {
        const them = all.map((it) => gap(it) ? undefined : cell(it));
        if (them.includes(null)) return null;
        const some = them.filter((it) => it && (it.digits === undefined ? it.is : /[1-9]/.test(it.digits))), kinds = new Set(some.map((it) => it.of));
        // A number with nothing beside it is of the kind of the others, as long as that says nothing about how much it is.
        if (kinds.size > 1 && !['size', 'time', '%'].some((it) => kinds.has(it))) kinds.delete('');
        const tens = kinds.size > 1 ? null : point(them.flatMap((it) => it?.digits ?? []));
        if (!tens) return null;
        const out = them.map((it) => {
            if (!it) return NaN;
            if (it.digits === undefined) return it.is;
            const [whole, part = ''] = it.digits.split(tens);
            if (!/^(?:\d*|\d{1,3}(?:[.,'’ ]\d{2,3})*[.,'’ ]\d{3})$/.test(whole) || !/^\d*$/.test(part)) return null;
            return Number(whole.replace(/\D/g, '') + '.' + part + '0') * it.by;
        });
        return out.includes(null) ? null : out;
    };
    // Rows of cells: "Mon | 214; Tue | 198", or the same as JSON. A first row of words alone names the columns.
    const rows = (words) => {
        let all;
        try {
            all = JSON.parse(words);
            if (!Array.isArray(all)) all = Object.entries(all);
            all = all.map((it, n) => Array.isArray(it) ? it : it && typeof it === 'object' ? Object.values(it) : [n + 1, it]);
        } catch {
            all = words.split(/[;\n]/).map((it) => it.split('|').map((it) => it.trim())).filter((it) => it.some(Boolean));
        }
        const heads = all.length > 1 && all[0].length > 1 && all[0].slice(1).every((it) => !gap(it) && !cell(it)) ? all.shift().map(String) : null;
        return { heads, rows: all.slice(0, 400) };
    };
    const svg = (points, name) => {
        const it = document.createElementNS('http://www.w3.org/2000/svg', 'svg'), path = document.createElementNS(it.namespaceURI, 'path');
        it.setAttribute('viewBox', '0 0 100 100');
        it.setAttribute('preserveAspectRatio', 'none');
        it.setAttribute('aria-hidden', 'true');
        it.setAttribute('class', name);
        path.setAttribute('d', points.map((it, n) => it ? (points[n - 1] ? 'L' : 'M') + it[0].toFixed(2) + ' ' + it[1].toFixed(2) : '').join(''));
        it.append(path);
        return it;
    };

    const curve = (at) => {
        const values = at.dataset.curve.split(/[,;|\s]+/).map(Number).filter(Number.isFinite);
        at.querySelector(':scope > .curve')?.remove();
        if (values.length < 2) return;
        const least = Math.min(...values), most = Math.max(...values), whole = most - least || 1;
        at.append(svg(values.map((it, n) => [n / (values.length - 1) * 100, 96 - (it - least) / whole * 92]), 'curve'));
    };

    // Numbers of more than one kind have no common height. They stand there as they were given.
    const listed = (at, title, heads, them) => {
        const list = make('table'), row = (all, what) => {
            const it = make('tr');
            it.append(...all.map((words) => make(what, '', words ?? '')));
            return it;
        };
        if (heads) list.append(row(heads, 'th'));
        list.append(...them.map((all) => row(all, 'td')));
        const head = make('div', 'graph-head');
        head.append(make('b', '', title));
        for (const it of ['role', 'aria-label']) at.removeAttribute(it);
        at.replaceChildren(...(title ? [head] : []), list);
    };

    const chart = (at, bars) => {
        const { heads, rows: them } = rows(bars ? at.dataset.bars : at.dataset.lines);
        const wide = Math.min(4, Math.max(0, ...them.map((it) => it.length - 1)));
        const every = numbers(them.flatMap((row) => Array.from({ length: wide }, (_, n) => row[n + 1])));
        const title = at.dataset.title || at.querySelector(':scope > figcaption')?.textContent || '';
        if (title) at.dataset.title = title;
        at.classList.add('graph');
        if (!every) return listed(at, title, heads, them);
        const value = (row, n) => every[row * wide + n], values = every.filter(Number.isFinite);
        if (!values.length) return at.replaceChildren(make('p', 'lost', 'There is nothing to draw yet.'));
        // A bar begins at nothing. A line shows how something goes, and has its own ground.
        const low = Math.min(...values), high = Math.max(...values);
        const from = bars || low < 0 && high > 0 || low >= 0 && low < (high - low) ? Math.min(0, low) : low - (high - low || 1) * 0.25;
        const to = Math.max(bars ? 0 : -Infinity, high), whole = to - from || 1;
        const up = (it) => (it - from) / whole * 100, slot = 100 / them.length;
        const grey = (n) => wide > 1 ? 'grey-' + n : 'alone';
        const head = make('div', 'graph-head'), field = make('div', 'field'), plot = make('div', 'plot'), names = make('div', 'names');
        if (title) head.append(make('b', '', title));
        if (wide > 1) for (let n = 0; n < wide; n += 1) {
            const key = make('span');
            key.append(make('i', 'graph-key ' + grey(n)), heads?.[n + 1] ?? String(n + 1));
            head.append(key);
        }
        plot.classList.toggle('below', bars && low < 0);
        const room = at.clientWidth || 640, long = Math.max(...them.map((row) => String(row[0]).length)) * 6.6 + 10;
        const said = Math.max(...them.map((row) => String(row[1] ?? '').length)) * 7 + 4;
        field.classList.toggle('many', !bars || wide > 1 || room / them.length < said);
        const each = Math.max(1, Math.ceil(Math.min(long, 90) * them.length / room));
        names.style.setProperty('--each', each);
        const paths = Array.from({ length: wide }, () => []);
        them.forEach((row, x) => {
            const one = make('div', 'slot');
            one.style.cssText = `left:${x * slot}%;width:${slot}%`;
            one.title = [row[0], ...row.slice(1, wide + 1).map((it, n) => (wide > 1 ? (heads?.[n + 1] ?? n + 1) + ' ' : '') + it)].join('\n');
            for (let n = 0; n < wide; n += 1) {
                const it = value(x, n);
                if (!Number.isFinite(it)) {
                    paths[n].push(null);
                    continue;
                }
                const mark = make('i', (bars ? 'bar ' : 'dot ') + grey(n)), says = make('span', 'says', String(row[n + 1]));
                if (bars) {
                    mark.classList.toggle('under', it < 0);
                    mark.style.cssText = `height:${Math.abs(it) / whole * 100}%;bottom:${up(Math.min(it, 0))}%`;
                } else {
                    mark.classList.toggle('last', wide === 1 && x === them.length - 1 || !Number.isFinite(value(x - 1, n)) && !Number.isFinite(value(x + 1, n)));
                    mark.style.bottom = up(it) + '%';
                    paths[n].push([(x + 0.5) * slot, 100 - up(it)]);
                }
                if (wide === 1) mark.append(says);
                one.append(mark);
            }
            plot.append(one);
            if (x % each === 0) {
                const name = make('span', '', String(row[0]));
                name.style.left = (x + 0.5) * slot + '%';
                names.append(name);
            }
        });
        paths.forEach((points, n) => { if (points.length > 1) plot.prepend(svg(points, grey(n))); });
        at.style.setProperty('--slot', room / them.length + 'px');
        field.append(plot);
        at.setAttribute('role', 'img');
        at.setAttribute('aria-label', [title, ...them.slice(0, 40).map((row) => row.join(' '))].filter(Boolean).join('. '));
        at.replaceChildren(...(head.childNodes.length ? [head] : []), field, names);
    };

    const tabs = (at) => {
        const them = [...at.children].filter((it) => it.dataset.tab !== undefined);
        const was = [...at.children].find((it) => it.getAttribute('role') === 'tablist');
        const list = was ?? make('div');
        const chosen = Math.max(0, [...list.children].findIndex((it) => it.ariaSelected === 'true'));
        if (list.children.length === them.length && them.length) return;
        list.setAttribute('role', 'tablist');
        const picks = (n, keys) => them.forEach((it, m) => {
            it.hidden = n !== m;
            const button = list.children[m];
            button.setAttribute('aria-selected', String(n === m));
            button.tabIndex = n === m ? 0 : -1;
            if (n === m && keys) button.focus();
        }) ?? dress();
        list.replaceChildren(...them.map((it, n) => {
            const button = make('button', '', it.dataset.tab);
            it.setAttribute('role', 'tabpanel');
            button.type = 'button';
            button.setAttribute('role', 'tab');
            button.addEventListener('click', () => picks(n));
            button.addEventListener('keydown', (key) => {
                const way = { ArrowLeft: -1, ArrowRight: 1 }[key.key];
                if (way) picks((n + way + them.length) % them.length, true);
            });
            return button;
        }));
        if (!was) at.prepend(list);
        if (them.length) picks(Math.min(chosen, them.length - 1));
    };

    // In the talk a long table shows how it begins. All of it is where the page stands large.
    const FOLDS = 20, FIRST = 12;
    const table = (at) => {
        const body = [...at.rows].filter((it) => !it.closest('thead') && it.querySelector('td'));
        const wide = Math.max(0, ...[...at.rows].slice(0, 50).map((it) => it.cells.length));
        for (let n = 1; n < wide; n += 1) {
            const cells = body.slice(0, 50).map((it) => it.cells[n]).filter((it) => it && it.colSpan === 1);
            const said = cells.filter((it) => !gap(it.textContent));
            if (said.length && said.every((it) => !it.children.length && cell(it.textContent)?.of.length < 5)) {
                for (const row of at.rows) row.cells[n]?.classList.add('num');
            }
        }
        if (!at.parentElement.classList.contains('goes-on')) {
            const room = make('div', 'goes-on');
            at.replaceWith(room);
            room.append(at);
        }
        const folds = root.dataset.in === 'talk' && body.length > FOLDS;
        body.forEach((it, n) => { if (folds && n >= FIRST) it.hidden = true; });
        const next = at.parentElement.nextElementSibling;
        const more = next?.classList.contains('show-all') ? next : null;
        if (!folds) return more?.remove();
        const button = more ?? make('button', 'show-all');
        button.type = 'button';
        button.textContent = `Show all ${body.length}`;
        button.onclick = () => asks({ open: 1 });
        if (!more) at.parentElement.after(button);
    };

    // What a file says, put into what the agent wrote once: `data-each="cards"` stands there once for each of them, and `{name}`
    // is a word of it. It is text and never code.
    // Whoever does not know it asks further out: `scopes` begins with the innermost.
    const at_path = (scopes, path) => {
        if (path === '.' || path === '') return Object.hasOwn(Object(scopes[0]), '.') ? scopes[0]['.'] : scopes[0];
        const names = path.split('.'), its = scopes.find((it) => it !== undefined && it !== null && Object.hasOwn(Object(it), names[0]));
        return names.reduce((it, name) => it?.[name], its);
    };
    // A list by itself, and that is every CSV, is called `rows`.
    const scope_of = (data) => Array.isArray(data) ? [data, { rows: data }] : [data];
    const PLACE = /\{([\w.-]+)\}/g;
    const shown = (it) => it === undefined || it === null ? '' : typeof it === 'object' ? JSON.stringify(it) : String(it);
    let templates = new WeakMap();
    const drawn = new WeakMap();
    const fills = (at, scopes) => {
        if (at.nodeType === 3) {
            const its = templates.get(at) ?? (/\{[\w.-]+\}/.test(at.data) ? at.data : '');
            if (!its) return;
            templates.set(at, its);
            const says = its.replace(PLACE, (_, path) => shown(at_path(scopes, path)));
            if (at.data !== says) at.data = says;
            return;
        }
        if (at.nodeType !== 1 || /^(SCRIPT|STYLE)$/.test(at.tagName)) return;
        if (at.dataset?.each !== undefined) {
            const template = templates.get(at) ?? [...at.childNodes].map((it) => it.cloneNode(true));
            templates.set(at, template);
            const found = at_path(scopes, at.dataset.each);
            const them = Array.isArray(found) ? found : found && typeof found === 'object' ? Object.entries(found).map(([name, it]) => ({ name, value: it, ...(typeof it === 'object' ? it : {}) })) : [];
            at.replaceChildren(...them.slice(0, 2000).flatMap((one, n) => template.map((it) => {
                const its = it.cloneNode(true);
                fills(its, [typeof one === 'object' && one ? { n: n + 1, ...one } : { n: n + 1, value: one, '.': one }, ...scopes]);
                return its;
            })));
            return;
        }
        let its = templates.get(at);
        if (!its) templates.set(at, its = [...at.attributes].filter((it) => !/^on/i.test(it.name) && /\{[\w.-]+\}/.test(it.value)).map((it) => [it.name, it.value]));
        for (const [name, value] of its) at.setAttribute(name, value.replace(PLACE, (_, path) => shown(at_path(scopes, path))));
        for (const it of [...at.childNodes]) fills(it, scopes);
    };
    const has = (it) => {
        data = it;
        if (document.body && root.dataset.data !== undefined) {
            fills(document.body, scope_of(data));
            // Its rows are new ones, so each table folds again and puts its numbers to the right.
            for (const it of all(document.body, 'table')) drawn.delete(it);
        }
        if (data !== null) for (const does of hears) try { does(data); } catch (why) { console.error(why); }
        dress();
    };

    const once = (at, by, does) => {
        if (drawn.get(at) === by) return;
        drawn.set(at, by);
        does(at);
    };
    let room = 0;
    const dress = () => {
        const body = document.body;
        if (!body) return;
        for (const at of all(body, '[data-bars]')) once(at, at.dataset.bars + at.clientWidth, () => chart(at, true));
        for (const at of all(body, '[data-lines]')) once(at, at.dataset.lines + at.clientWidth, () => chart(at, false));
        for (const at of all(body, '[data-curve]')) once(at, at.dataset.curve, curve);
        for (const at of all(body, '.tabs')) tabs(at);
        for (const at of all(body, 'table')) once(at, at.rows.length + ' ' + at.rows[at.rows.length - 1]?.textContent, table);
    };

    // While the agent still writes, its page is here as far as it is written, and only what is new comes. Nothing in it runs yet.
    const same = (a, b) => a.nodeType === b.nodeType && a.nodeName === b.nodeName;
    const grows = (at, to, new_) => {
        const was = [...at.childNodes], now = [...to.childNodes];
        now.forEach((it, n) => {
            const old = was[n];
            if (!old) {
                const its = document.importNode(it, true);
                if (its.nodeType === 1 && !new_) its.classList.add('comes');
                return at.append(its);
            }
            if (!same(old, it)) return old.replaceWith(document.importNode(it, true));
            if (it.nodeType !== 1) return old.data !== it.data ? void (old.data = it.data) : undefined;
            for (const { name, value } of it.attributes) if (name !== 'class' && old.getAttribute(name) !== value) old.setAttribute(name, value);
            for (const name of it.classList) old.classList.add(name);
            grows(old, it, new_);
        });
        was.slice(now.length).forEach((it) => it.remove());
    };
    // What the kit itself put there is not in what the agent writes: it goes before, and is made anew behind.
    const undress = (at) => {
        for (const it of all(at, '.show-all, .curve, .tabs > [role=tablist]')) it.remove();
        for (const it of all(at, '.goes-on')) it.replaceWith(...it.childNodes);
        for (const it of all(at, '.graph')) it.replaceChildren();
        for (const it of all(at, 'tr[hidden], .tabs > [hidden]')) it.hidden = false;
    };
    const writes = (html) => {
        const to = new DOMParser().parseFromString(html, 'text/html');
        for (const it of all(to, 'script, iframe, object, embed, base, meta, link')) it.remove();
        // Nothing runs before all of it is there.
        for (const it of all(to, '*')) for (const { name } of [...it.attributes]) if (/^on/i.test(name)) it.removeAttribute(name);
        root.dataset.writes = '';
        undress(document.body);
        const looks = [...all(to.head, 'style')];
        for (const it of looks.reverse()) to.body.prepend(it);
        if (data === undefined) {
            grows(document.body, to.body, !document.body.childNodes.length);
        } else {
            // What a file said stands where the words of the agent were.
            templates = new WeakMap();
            document.body.replaceChildren(...[...to.body.childNodes].map((it) => document.importNode(it, true)));
            fills(document.body, scope_of(data));
        }
        for (const it of all(document.body, '[data-bars], [data-lines], [data-curve], table')) drawn.delete(it);
        dress();
    };

    addEventListener('message', (at) => {
        // Only the page around it. What it sends comes from the window, or from nobody.
        if (at.source !== above || typeof at.data !== 'object' || !at.data || !('nova' in at.data)) return;
        // The press before it lets nothing be said for this, and that goes ahead of whatever is said now.
        asks({ back: 1 });
        const { style, data, html } = at.data.nova ?? {};
        if (typeof style === 'string') document.getElementById('nova-look').textContent = style;
        if (data !== undefined) has(data);
        if (typeof html === 'string') writes(html);
        tells({ did: at.data.n });
    }, true);

    addEventListener('click', (at) => {
        const it = at.target instanceof Element && at.target.closest('[data-say]');
        if (it && !it.disabled) nova.say(it.dataset.say || it.textContent.trim());
    });
    addEventListener('submit', (at) => at.preventDefault());

    addEventListener('DOMContentLoaded', () => {
        const its = document.getElementById('nova-data');
        if (its) has(JSON.parse(its.textContent));
        dress();
        let asked = false;
        const again = () => {
            if (asked) return;
            asked = true;
            queueMicrotask(() => { asked = false; dress(); });
        };
        new MutationObserver(again).observe(document.body, { childList: true, subtree: true, attributes: true, attributeFilter: ['data-bars', 'data-lines', 'data-curve'] });
        new ResizeObserver(() => {
            if (room !== root.clientWidth) { room = root.clientWidth; again(); }
            tells({ high: Math.ceil(document.body.getBoundingClientRect().height) });
        }).observe(document.body);
    });
    addEventListener('wheel', (at) => {
        if (at.defaultPrevented || at.ctrlKey) return;
        for (let it = at.target; it instanceof Element; it = it.parentElement) {
            const room = it.scrollHeight - it.clientHeight, way = getComputedStyle(it).overflowY;
            const scrolls = it === root ? way !== 'hidden' : way === 'auto' || way === 'scroll';
            if (scrolls && room > 1 && (at.deltaY < 0 ? it.scrollTop > 0 : it.scrollTop < room - 1)) return;
        }
        tells({ wheel: at.deltaY });
    }, { passive: true });
}
