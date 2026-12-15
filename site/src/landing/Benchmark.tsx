// Offline dev builds at 6c8705f31. Each plot names its own baseline and reproduction command.
const results = {
  brain: {
    title: 'Handoff fields retained',
    labels: ['Previous Nova', 'Brain'],
    values: [3, 8],
    unit: ' / 8',
    method: 'The same interrupted task on Nova 90b6c1bd0 and the new runtime. We looked for eight details, including the changed file and failed check. In a separate 200-turn thread, median context preparation fell from 352.3 to 11.4 μs with an idle cache, over 501 samples in memory.',
    command: 'node scripts/evals/brain-bench.mjs',
  },
  parallax: {
    title: 'Commands run',
    labels: ['Linear search', 'Parallax'],
    values: [607, 338],
    unit: '',
    method: 'Across 20 synthetic regressions, linear search tried one change at a time. Parallax tested groups of changes. Both returned the expected verdict on all 20 cases, including the inconclusive ones.',
    command: 'node scripts/evals/parallax-bench.mjs',
  },
  worktree: {
    title: 'Time to first check',
    labels: ['Cold worktree', 'Warm worktree'],
    values: [253.5, 167.5],
    unit: ' ms',
    method: 'Median of six paired local Rust builds, including worktree creation. Reusing a compiled dependency took longer to set up (146.5 vs 113.5 ms), but the first check finished sooner. This measures local setup and checking, excluding network time.',
    command: 'cargo run --offline --locked -p sequence-core --example warm_worktree',
  },
};

export function Benchmark({ name }: { name: keyof typeof results }) {
  const { title, labels, values, unit, method, command } = results[name];
  return (
    <div className="benchmark">
      <strong>
        {name === 'brain'
          ? 'All eight details carried forward'
          : `${Math.round(100 * (1 - values[1] / values[0]))}% ${name === 'parallax' ? 'fewer commands' : 'less time to first check'}`}
      </strong>
      <figure aria-label={title}>
        <figcaption>{title}</figcaption>
        {values.map((value, i) => (
          <div className="sample" key={labels[i]}>
            <span>{labels[i]}</span>
            {name === 'brain' ? (
              <div className="waffle" aria-hidden="true">
                {Array.from({ length: Math.max(...values) }, (_, n) => <i key={n} data-filled={n < value} />)}
              </div>
            ) : (
              <div className="bar" aria-hidden="true"><i style={{ width: `${100 * value / Math.max(...values)}%` }} /></div>
            )}
            <data value={value}>{value}{unit}</data>
          </div>
        ))}
      </figure>
      <details>
        <summary>How we measured</summary>
        <p>{method}</p>
        <p>Apple M5, macOS 26.6.2, development build at <code>6c8705f31</code>.</p>
        <code>{command}</code>
      </details>
    </div>
  );
}
