// Offline dev builds at 6c8705f31. Each plot names its own baseline and reproduction command.
const results = {
  brain: {
    title: 'Handoff fields retained',
    labels: ['Chat history handoff', 'Nova Brain'],
    values: [3, 8],
    unit: ' / 8',
    method: 'The same interrupted task on Nova 90b6c1bd0 and the new runtime. We looked for eight details, including the changed file and failed check. In a separate 200-turn thread, median context preparation fell from 352.3 to 11.4 μs with an idle cache, over 501 samples in memory.',
    command: 'node scripts/evals/brain-bench.mjs',
  },
  parallax: {
    title: 'Commands run',
    labels: ['One change at a time', 'Parallax'],
    values: [607, 338],
    unit: '',
    method: 'Across 20 local test cases, linear search tried one change at a time. Parallax tested groups of changes. Both returned the expected verdict on all 20 cases, including the inconclusive ones.',
    command: 'node scripts/evals/parallax-bench.mjs',
  },
  worktree: {
    title: 'Time to first check',
    labels: ['Build from scratch', 'Reuse compiled code'],
    values: [253.5, 167.5],
    unit: ' ms',
    method: 'Median of six paired local Rust builds, including worktree creation. Reusing a compiled dependency took longer to set up (146.5 vs 113.5 ms), but the first check finished sooner. This measures local setup and checking, excluding network time.',
    command: 'cargo run --offline --locked -p sequence-core --example warm_worktree',
  },
};

const fields = ['Task', 'Scope', 'Partial reply', 'Test command', 'Exit code', 'File edited', 'Failed check', 'Recheck flag'];
const setup = [113.5, 146.5];

export function Benchmark({ name }: { name: keyof typeof results }) {
  const { title, labels, values, unit } = results[name];
  return (
    <div className="benchmark">
      <strong>
        {name === 'brain'
          ? '8 of 8 details remembered'
          : `${Math.round(100 * (1 - values[1] / values[0]))}% ${name === 'parallax' ? 'fewer commands' : 'less time to first check'}`}
      </strong>
      <figure aria-label={title}>
        <figcaption>{title} / {name === 'brain' ? 'One interrupted local task' : name === 'parallax' ? '20 local test cases' : 'Six paired local builds, median'}</figcaption>
        {values.map((value, i) => (
          <div className="sample" key={labels[i]}>
            <span>{labels[i]}</span>
            {name === 'brain' ? (
              <div className="fields" aria-hidden="true">
                {fields.map((field, n) => <i key={field} title={field} data-kept={n < value} />)}
              </div>
            ) : name === 'parallax' ? (
              <div className="waffle" aria-hidden="true">
                {Array.from({ length: Math.ceil(Math.max(...values) / 10) }, (_, n) => {
                  const count = Math.min(10, Math.max(0, value - n * 10));
                  return <span key={n} data-commands={count}><i style={{ width: count * 10 + '%' }} /></span>;
                })}
              </div>
            ) : (
              <div className="timeline" data-setup={setup[i]} data-total={value}>
                <div style={{ width: (value / 300 * 100) + '%' }}>
                  <i style={{ width: (setup[i] / value * 100) + '%' }} />
                </div>
                <small>Setup finished at {setup[i]} ms</small>
              </div>
            )}
            <data value={value}>{value}{unit}</data>
          </div>
        ))}
        {name === 'parallax' && <p>One square is 10 commands. Parallax ran {values[0] - values[1]} fewer.</p>}
        {name === 'brain' && <p>Brain also kept the test command, exit code, changed file, failure and recheck flag.</p>}
        {name === 'worktree' && <p>Setup took longer. The first check finished {values[0] - values[1]} ms sooner.</p>}
      </figure>
    </div>
  );
}
