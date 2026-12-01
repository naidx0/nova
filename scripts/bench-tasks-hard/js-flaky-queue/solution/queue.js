// Run async tasks with a concurrency limit (see README.md).
function runLimited(tasks, limit) {
  if (!Number.isInteger(limit) || limit < 1) throw new RangeError(`limit must be a positive integer, got ${limit}`);
  const results = new Array(tasks.length);
  let next = 0;
  let active = 0;
  let failed = false;
  return new Promise((resolve, reject) => {
    const pump = () => {
      if (failed) return;
      if (next === tasks.length && active === 0) return resolve(results);
      while (active < limit && next < tasks.length) {
        const index = next++;
        active++;
        Promise.resolve().then(tasks[index]).then((value) => {
          results[index] = value;
          active--;
          pump();
        }, (err) => { failed = true; reject(err); });
      }
    };
    pump();
  });
}

module.exports = { runLimited };
