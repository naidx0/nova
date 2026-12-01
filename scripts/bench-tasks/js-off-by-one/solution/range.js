// range(start, end): every integer from start up to and including end, in order.
function range(start, end) {
  const out = [];
  for (let i = start; i <= end; i++) out.push(i);
  return out;
}
module.exports = { range };
