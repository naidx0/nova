// Runs at the end of an example, in a test only. It looks at the page as it stands and says as a wheel how it is: 1 when all is
// well, and 100 times the number of the first thing that is not, with why in the console.
{
    const seen = document.createElement('canvas').getContext('2d', { willReadFrequently: true });
    const all = (what) => [...document.body.querySelectorAll(what)], shows = (it) => it.checkVisibility();
    const light = ([r, g, b]) => [r, g, b].map((it) => it / 255).map((it) => it <= 0.04045 ? it / 12.92 : ((it + 0.055) / 1.055) ** 2.4)
        .reduce((sum, it, n) => sum + it * [0.2126, 0.7152, 0.0722][n], 0);
    const reads = (at) => {
        // What it is drawn over: a number above its bar is in the bar and yet not on it.
        const on = [], { left, right, top, bottom } = at.getBoundingClientRect(), [x, y] = [(left + right) / 2, (top + bottom) / 2];
        for (let it = at; it; it = it.parentElement) {
            const under = it.getBoundingClientRect(), root = it === document.documentElement;
            if (it === at || root || under.left <= x && x <= under.right && under.top <= y && y <= under.bottom) on.unshift(getComputedStyle(it).backgroundColor);
        }
        const paint = (it) => { seen.fillStyle = it; seen.fillRect(0, 0, 1, 1); return light(seen.getImageData(0, 0, 1, 1).data); };
        on.forEach(paint);
        const [ground, words] = [light(seen.getImageData(0, 0, 1, 1).data), paint(getComputedStyle(at).color)];
        return (Math.max(ground, words) + 0.05) / (Math.min(ground, words) + 0.05);
    };
    const checks = [
        // Whole: nothing goes out at the side but what is in a place that scrolls by itself.
        () => all('*').filter((it) => shows(it) && !it.closest('.goes-on, svg, .plot, .names') && it.getBoundingClientRect().right > innerWidth + 1),
        () => document.documentElement.scrollWidth > innerWidth ? [document.body] : [],
        // Drawn: every chart and every small curve.
        () => all('[data-bars]').filter((it) => shows(it) && !it.querySelector('.bar')),
        () => all('[data-lines], [data-curve]').filter((it) => shows(it) && !it.querySelector('path')),
        // Read: words stand out from what they stand on, in this look.
        () => all('*').filter((it) => shows(it) && !it.closest('svg, :disabled') && [...it.childNodes].some((it) => it.nodeType === 3 && it.data.trim()) && reads(it) < 4.5),
        // Filled: no word of a template is left.
        () => /\{[\w.-]+\}/.test(document.body.innerText) ? [document.body] : [],
        // Large enough to press.
        () => all('button, input:not([type=checkbox], [type=radio], [type=range]), select').filter((it) => shows(it) && it.getBoundingClientRect().height < 24),
        () => document.body.innerText.trim().length < 20 ? [document.body] : [],
    ];
    const looks = () => setTimeout(() => {
        const n = checks.findIndex((it) => { const bad = it(); if (bad.length) console.error('not so', it.toString().slice(6, 120), bad[0].outerHTML.slice(0, 200)); return bad.length; });
        parent.postMessage({ wheel: n < 0 ? 1 : (n + 1) * 100 }, '*');
    }, 50);
    addEventListener('load', looks);
    addEventListener('message', looks);
}
