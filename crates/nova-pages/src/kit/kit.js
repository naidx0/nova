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

    // "1,240", "€320", "-4.5%": the number in it, or NaN when there is more than a sign or a unit around it.
    const number = (it) => {
        if (typeof it === 'number') return it;
        const found = /^[^\d\w.,+−-]{0,3}\s?([+−-]?)[^\d\w.,+−-]{0,3}(\d[\d,' ]*(?:\.\d+)?|\.\d+)\s?(?:[^\d\s]{1,4})?$/u.exec(String(it).trim());
        return found ? Number((/[−-]/.test(found[1]) ? '-' : '') + found[2].replace(/[,' ]/g, '')) : NaN;
    };
    // Rows of cells: "Mon | 214; Tue | 198", or the same as JSON. A first row without numbers names the columns.
    const rows = (words) => {
        let all;
        try {
            all = JSON.parse(words);
            if (!Array.isArray(all)) all = Object.entries(all);
            all = all.map((it, n) => Array.isArray(it) ? it : it && typeof it === 'object' ? Object.values(it) : [n + 1, it]);
        } catch {
            all = words.split(/[;\n]/).map((it) => it.split('|').map((it) => it.trim())).filter((it) => it.some(Boolean));
        }
        const heads = all.length > 1 && all[0].slice(1).every((it) => Number.isNaN(number(it))) ? all.shift().map(String) : null;
        return { heads, rows: all.filter((it) => it.length > 1).slice(0, 400) };
    };
    const svg = (points, name) => {
        const it = document.createElementNS('http://www.w3.org/2000/svg', 'svg'), path = document.createElementNS(it.namespaceURI, 'path');
        it.setAttribute('viewBox', '0 0 100 100');
        it.setAttribute('preserveAspectRatio', 'none');
        it.setAttribute('aria-hidden', 'true');
        it.setAttribute('class', name);
        path.setAttribute('d', points.map(([x, y], n) => (n ? 'L' : 'M') + x.toFixed(2) + ' ' + y.toFixed(2)).join(''));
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

    const chart = (at, bars) => {
        const { heads, rows: them } = rows(bars ? at.dataset.bars : at.dataset.lines);
        const wide = Math.min(4, Math.max(0, ...them.map((it) => it.length - 1)));
        const value = (row, n) => number(row[n + 1] ?? '');
        const values = them.flatMap((row) => Array.from({ length: wide }, (_, n) => value(row, n))).filter(Number.isFinite);
        const title = at.dataset.title || at.querySelector(':scope > figcaption')?.textContent || '';
        if (title) at.dataset.title = title;
        at.classList.add('graph');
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
        const said = Math.max(...them.map((row) => String(row[1]).length)) * 7 + 4;
        field.classList.toggle('many', !bars || wide > 1 || room / them.length < said);
        const each = Math.max(1, Math.ceil(Math.min(long, 90) * them.length / room));
        names.style.setProperty('--each', each);
        const paths = Array.from({ length: wide }, () => []);
        them.forEach((row, x) => {
            const one = make('div', 'slot');
            one.style.cssText = `left:${x * slot}%;width:${slot}%`;
            one.title = [row[0], ...row.slice(1, wide + 1).map((it, n) => (wide > 1 ? (heads?.[n + 1] ?? n + 1) + ' ' : '') + it)].join('\n');
            for (let n = 0; n < wide; n += 1) {
                const it = value(row, n);
                if (!Number.isFinite(it)) continue;
                const mark = make('i', (bars ? 'bar ' : 'dot ') + grey(n)), says = make('span', 'says', String(row[n + 1]));
                if (bars) {
                    mark.classList.toggle('under', it < 0);
                    mark.style.cssText = `height:${Math.abs(it) / whole * 100}%;bottom:${up(Math.min(it, 0))}%`;
                } else {
                    mark.classList.toggle('last', wide === 1 && x === them.length - 1);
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
            const said = cells.filter((it) => it.textContent.trim() && !/^[-–—−]$/.test(it.textContent.trim()));
            if (said.length && said.every((it) => !it.children.length && !Number.isNaN(number(it.textContent)))) {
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
    const at_path = (it, path) => path === '.' || path === '' ? it : path.split('.').reduce((it, name) => it?.[name], it);
    const PLACE = /\{([\w.-]+)\}/g;
    const shown = (it) => it === undefined || it === null ? '' : typeof it === 'object' ? JSON.stringify(it) : String(it);
    let templates = new WeakMap();
    const fills = (at, scope) => {
        if (at.nodeType === 3) {
            const its = templates.get(at) ?? (/\{[\w.-]+\}/.test(at.data) ? at.data : '');
            if (!its) return;
            templates.set(at, its);
            const says = its.replace(PLACE, (_, path) => shown(at_path(scope, path)));
            if (at.data !== says) at.data = says;
            return;
        }
        if (at.nodeType !== 1 || /^(SCRIPT|STYLE)$/.test(at.tagName)) return;
        if (at.dataset?.each !== undefined) {
            const template = templates.get(at) ?? [...at.childNodes].map((it) => it.cloneNode(true));
            templates.set(at, template);
            const found = at_path(scope, at.dataset.each);
            const them = Array.isArray(found) ? found : found && typeof found === 'object' ? Object.entries(found).map(([name, it]) => ({ name, value: it, ...(typeof it === 'object' ? it : {}) })) : [];
            at.replaceChildren(...them.slice(0, 2000).flatMap((one, n) => template.map((it) => {
                const its = it.cloneNode(true);
                fills(its, typeof one === 'object' && one ? { n: n + 1, ...one } : { n: n + 1, value: one, '.': one });
                return its;
            })));
            return;
        }
        let its = templates.get(at);
        if (!its) templates.set(at, its = [...at.attributes].filter((it) => !/^on/i.test(it.name) && /\{[\w.-]+\}/.test(it.value)).map((it) => [it.name, it.value]));
        for (const [name, value] of its) at.setAttribute(name, value.replace(PLACE, (_, path) => shown(at_path(scope, path))));
        for (const it of [...at.childNodes]) fills(it, scope);
    };
    const has = (it) => {
        data = it;
        if (document.body && root.dataset.data !== undefined) fills(document.body, data);
        if (data !== null) for (const does of hears) try { does(data); } catch (why) { console.error(why); }
        dress();
    };

    const drawn = new WeakMap();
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
            fills(document.body, data);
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
