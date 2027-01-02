//! For the tests of extensions on Windows and on a Mac.

/// A password manager as the real ones are built: a sign in the field that a site cannot reach, a list in a frame of its own,
/// a worker that has the vault, and a small window. The vault is made up, and only `#new` puts something into it.
pub const KEYS: [(&str, &str); 7] = [
    (
        "manifest.json",
        r#"{ "manifest_version": 3, "name": "Key Hat", "version": "1.0", "permissions": ["storage", "tabs", "activeTab"],
        "host_permissions": ["<all_urls>"], "background": { "service_worker": "back.js" },
        "web_accessible_resources": [{ "resources": ["list.html"], "matches": ["<all_urls>"] }],
        "content_scripts": [{ "matches": ["<all_urls>"], "js": ["in.js"] }], "action": { "default_popup": "small.html" } }"#,
    ),
    (
        "back.js",
        "chrome.runtime.onMessage.addListener((what, from, say) => {
          (async () => {
            if (what === 'new') return say(await chrome.storage.local.set({ vault: { name: 'ada', word: 'tiger-4711' } }));
            const { vault } = await chrome.storage.local.get(), [front] = await chrome.tabs.query({ active: true, currentWindow: true });
            if (what === 'has') return say(!!vault);
            await chrome.tabs.sendMessage((from.tab ?? front).id, vault ?? {});
            say(true);
          })().catch((it) => say(String(it)));
          return true;
        });",
    ),
    (
        "in.js",
        "const pass = document.querySelector('input[type=password]');
        chrome.runtime.onMessage.addListener(({ name = '', word = '' }) => {
          for (const [el, value] of [[pass.form.querySelector('input'), name], [pass, word]]) {
            el.value = value;
            for (const kind of ['input', 'change']) el.dispatchEvent(new Event(kind, { bubbles: true }));
          }
          document.title = `keys filled ${word.length}`;
        });
        (async () => {
          if (location.hash === '#new') await chrome.runtime.sendMessage('new');
          const has = await chrome.runtime.sendMessage('has');
          if (!pass) return;
          const at = document.createElement('div'), sign = document.createElement('button');
          at.attachShadow({ mode: 'closed' }).append(sign);
          sign.textContent = 'Keys';
          sign.onclick = (e) => {
            if (e.isTrusted) document.body.append(Object.assign(document.createElement('iframe'), { src: chrome.runtime.getURL('list.html'), style: 'position: fixed; left: 0; top: 200px; width: 200px; height: 100px' }));
          };
          pass.after(at);
          sign.focus();
          document.title = `keys ${has} ${pass.value.length}`;
        })();",
    ),
    ("list.html", "<!doctype html><style>button { position: fixed; inset: 0; width: 100% }</style><button id=ada>ada</button><script src=list.js></script>"),
    (
        "list.js",
        "const says = (what) => fetch(`${document.referrer || location.ancestorOrigins[0] + '/'}${what}`, { mode: 'no-cors' });
        ada.onclick = (e) => {
          says(`pressed-${e.isTrusted}`);
          if (e.isTrusted) chrome.runtime.sendMessage('fill').then((it) => says(`answered-${it}`), (it) => says(`failed-${it}`));
        };
        ada.focus();
        chrome.runtime.sendMessage('has').then((has) => {
          says(`listed-${has}`);
          const drawn = () => says(`drawn-${has}`);
          requestAnimationFrame(() => requestAnimationFrame(drawn));
          // macOS 26 draws no frame in a window that stands on no screen, as in the tests. By then it lies where it will lie.
          setTimeout(drawn, 1000);
        });",
    ),
    ("small.html", "<!doctype html><style>body { width: 200px; height: 80px }</style><script src=small.js></script><body>"),
    ("small.js", "chrome.runtime.sendMessage('fill').then(() => window.close());"),
];
