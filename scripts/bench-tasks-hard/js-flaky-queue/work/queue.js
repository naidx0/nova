// Run async tasks with a concurrency limit (see README.md).
function runLimited(tasks, limit) {
  if (!Number.isInteger(limit) || limit < 1) throw new RangeError(`limit must be a positive integer, got ${limit}`);
  const results = [];
  let next = 0;
  let active = 0;
  return new Promise((resolve, reject) => {
    const pump = () => {
      if (next === tasks.length && active === 0) return resolve(results);
      while (active < limit && next < tasks.length) {
        const task = tasks[next++];
        active++;
        Promise.resolve().then(task).then((value) => {
          results.push(value);
          active--;
          pump();
        }, reject);
      }
    };
    pump();
  });
}

module.exports = { runLimited };
