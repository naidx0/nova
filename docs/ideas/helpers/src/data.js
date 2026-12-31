// Made-up work of a made-up shop: 57 helpers in 6 batches over two days. Times are minutes after the batch began.
const MIN = 60000, DAY0 = Date.UTC(2026, 11, 30), at = (day, hour, min) => DAY0 + ((day * 24 + hour) * 60 + min) * MIN
const NOW = at(0, 16, 42)
const COMPUTERS = { mac: ['MacBook Pro', 'macbook'], office: ['Office PC', 'tower'], studio: ['Studio', 'studio'] }
const AGENTS = { c: ['claude', 'Opus 5.6'], s: ['claude', 'Sonnet 5.6'], x: ['codex', 'GPT-6.3 Astra'], g: ['grok', 'Neon'], a: ['antigravity', 'Neon'], o: ['omp', 'Sonnet 5.6'], d: ['devin', 'SWE-2'] }
// name, agent, computer, from, until, what came of it, and how it stands when it is not done
const TEXT = [
  { id: 'b1', day: -1, h: 10, m: 20, name: 'Compare the tills of five makers', all: [
    ['Till of maker one', 'c', 'mac', 0, 11, 'Good, but no refunds without a network'], ['Till of maker two', 'x', 'office', 0, 8, 'No printer smaller than 80 mm'], ['Till of maker three', 'g', 'mac', 0, 14, 'The only one that keeps its own stock'],
    ['Till of maker four', 'a', 'mac', 1, 9, 'Costs twice as much from the second year'], ['Till of maker five', 'd', 'office', 1, 17, 'No longer sold since October'], ['What other small shops say about them', 's', 'mac', 1, 21, 'Two of the five are praised'], ['One table of all five', 'c', 'mac', 22, 28, 'Maker three fits best']] },
  { id: 'b2', day: -1, h: 15, m: 10, name: 'Photos and words for 40 new jars', all: [
    ['Names', 'c', 'mac', 0, 6, '40 names, none twice'], ['Cut out the jars from all photos', 'g', 'studio', 2, 41, '40 photos without a background'], ['Words for the honey', 's', 'mac', 7, 19, '14 texts of 60 words'], ['Words for the jam', 's', 'mac', 7, 17, '16 texts of 60 words'], ['Words for the chutney', 'x', 'office', 7, 22, '10 texts of 60 words'],
    ['What is in each jar', 'o', 'mac', 8, 15, 'Taken from the 40 labels'], ['Weights', 'd', 'office', 8, 11, 'Three were wrong on the label'], ['French', 'c', 'mac', 23, 33, 'All 40'], ['German', 'c', 'mac', 23, 31, 'All 40'], ['Same light in every photo', 'a', 'studio', 42, 51, 'Six were too dark'], ['Read everything once more', 'c', 'mac', 43, 50, 'Two words changed']] },
  { id: 'b3', day: 0, h: 8, m: 50, name: 'Check every page on the phone', all: [
    ['Start page', 's', 'mac', 0, 4, 'Fine'], ['Shop', 's', 'mac', 0, 6, 'Fine'], ['One jar', 's', 'mac', 0, 5, 'The price stood under the photo'], ['Basket', 'g', 'mac', 0, 9, 'Mended: the sum was cut off'], ['Checkout', 'x', 'office', 0, 16, 'Mended: two fields overlapped'], ['Account', 'x', 'office', 0, 7, 'Fine'],
    ['Orders', 'a', 'mac', 5, 12, 'Fine'], ['Search', 'a', 'mac', 5, 14, 'The keyboard covered the results'], ['Opening hours', 's', 'mac', 6, 8, 'Fine'], ['Where we are', 's', 'mac', 7, 12, 'The map loads now'], ['Newsletter', 'o', 'mac', 9, 13, 'Fine'],
    ['All photos on one page', 'g', 'studio', 9, 24, 'The page never stopped loading', 'fail'], ['Pages from before 2024 that nobody links to any more', 'c', 'mac', 13, 27, 'Eleven of them, all readable'], ['Letters to print', 'd', 'office', 14, 18, 'Fine']] },
  { id: 'b4', day: 0, h: 10, m: 30, name: 'Find out why the receipt is one cent off', all: [
    ['Rounding on the receipt', 'c', 'mac', 0, 9, 'It rounds every line'], ['Rounding in the till', 'x', 'office', 0, 12, 'It rounds once, at the end'], ['Mend it in one place', 'c', 'mac', 13, 21, 'Both ask the same place now'], ['Receipts of last week', 'g', 'mac', 13, 17, '31 were one cent off']] },
  { id: 'b5', day: 0, h: 14, m: 5, name: 'Write the spring letter in four languages', all: [
    ['Draft', 'c', 'mac', 0, 9, '210 words'], ['German', 'c', 'mac', 10, 16, 'Same length'], ['French', 'c', 'mac', 10, 18, 'A little longer'], ['Spanish', 'x', 'office', 10, 15, 'Same length'], ['Italian', 'a', 'mac', 10, 21, 'A little longer'], ['Subject lines', 's', 'mac', 11, 14, 'Three for each language'],
    ['Pictures for the letter', 'g', 'studio', 11, 29, 'Four, each under 200 KB'], ['Send a test to every mail program', 'd', 'office', 22, 26, 'Stopped after 3 of 9', 'stop'], ['Read all four aloud to find what sounds wrong', 'c', 'mac', 30, 37, 'Five sentences changed']] },
  { id: 'b6', day: 0, h: 16, m: 18, name: 'Make the checkout ready for the market', all: [
    ['Speed', 'g', 'mac', 0, 4, 'Opens in 0.4 s'], ['Stock', 's', 'mac', 0, 6, 'All 412 jars are counted'], ['Prices', 'c', 'mac', 1, 18, 'May I change the prices in the shop too?', 'asks'], ['Connect the card reader', 'd', 'office', 2, 9, 'No driver for this reader on Windows', 'fail'],
    ['Till', 'x', 'office', 4, 0, 'Running the 34 tests of the till', 'work', 'Testing'], ['Colours of the buttons', 's', 'mac', 5, 8, 'Easier to read in the sun'], ['Receipts on the small printer', 'c', 'mac', 7, 0, 'Editing receipt.css', 'work', 'Writing'], ['Refunds', 'a', 'mac', 7, 16, 'Works, also in part'],
    ['Words at the checkout in German, French and Spanish', 'o', 'mac', 8, 20, '46 sentences in each'], ['Pay by card without a network', 'g', 'studio', 13, 0, 'Reading how the reader keeps payments', 'work', 'Reading'],
    ['Try a whole day of sales', 'x', 'office', 0, 0, 'Till', 'wait'], ['Print ten receipts and compare them', 'o', 'mac', 0, 0, 'Receipts on the small printer', 'wait']] },
]
const NEWS = { 'Till': 'All 34 tests pass', 'Receipts on the small printer': 'Fits on 58 mm paper', 'Pay by card without a network': 'Payments wait and go out later' }
const STARTS = { 'Try a whole day of sales': ['Selling 300 jars', 'Testing'], 'Print ten receipts and compare them': ['Printing 3 of 10', 'Working'] }
// The same two days a little later: nothing waits for anybody any more.
const ENDS = { 'Prices': [1, 20, 'Changed on 212 jars'], 'Connect the card reader': [2, 12, 'Works with the older driver'], 'Till': [4, 22, 'All 34 tests pass'], 'Receipts on the small printer': [7, 21, 'Fits on 58 mm paper'], 'Pay by card without a network': [13, 23, 'Payments wait and go out later'], 'Try a whole day of sales': [22, 24, '300 jars sold, nothing missing'], 'Print ten receipts and compare them': [21, 23, 'All ten are the same'] }
const OVER = TEXT.map(b => ({ ...b, all: b.all.map(it => b.id === 'b6' && ENDS[it[0]] ? [it[0], it[1], it[2], ...ENDS[it[0]]] : it[6] === 'fail' ? [...it.slice(0, 6), 'aside'] : it) }))
const make = all => {
  let who = 0
  const batches = [], helpers = []
  for (const b of all) {
    const began = at(b.day, b.h, b.m)
    batches.push({ id: b.id, name: b.name, day: b.day, began })
    b.all.forEach(([name, a, on, from, to, says, st = 'done', word], i) => {
      const runs = st === 'work' || st === 'asks', waits = st === 'wait'
      helpers.push({ id: b.id + i, b: b.id, who: who++, name, a, on, st, word, says: waits ? '' : says, after: waits ? b.id + b.all.findIndex(it => it[0] === says) : null, from: waits ? null : began + from * MIN, to: runs || waits ? null : began + to * MIN, asked: st === 'asks' ? began + to * MIN : null })
    })
  }
  return { batches, helpers }
}
const small = (name, m, all) => [{ id: 'b1', day: 0, h: 16, m, name, all }]
const WITH = {
  done: () => make(OVER),
  none: () => make([]),
  57: () => make(TEXT),
  3: () => make(small('Find out why the receipt is one cent off', 31, [['Rounding on the receipt', 'c', 'mac', 0, 7, 'It rounds every line'], ['Rounding in the till', 'x', 'office', 0, 0, 'Reading round.rs', 'work', 'Reading'], ['Receipts of last week', 'g', 'mac', 1, 0, 'Printing 18 of 31', 'work', 'Working']])),
  1: () => make(small('Write to the maker of the jars', 39, [['Letter', 'c', 'mac', 0, 0, 'Writing letter.md', 'work', 'Writing']])),
  all: () => make(small('Make the checkout ready for the market', 33, [['Speed', 'g', 'mac', 0, 0, 'Measuring the first page', 'work', 'Testing'], ['Stock', 's', 'mac', 0, 0, 'Counting jar 208 of 412', 'work', 'Working'], ['Prices', 'c', 'mac', 0, 0, 'Editing prices.csv', 'work', 'Writing'], ['Connect the card reader', 'd', 'office', 1, 0, 'Looking for the driver', 'work', 'Reading'], ['Till', 'x', 'office', 1, 0, 'Running the 34 tests of the till', 'work', 'Testing'], ['Colours of the buttons', 's', 'mac', 1, 0, 'Editing buttons.css', 'work', 'Writing'], ['Receipts on the small printer', 'c', 'mac', 2, 0, 'Editing receipt.css', 'work', 'Writing'], ['Refunds', 'a', 'mac', 2, 0, 'Reading refund.rs', 'work', 'Reading'], ['Words at the checkout in German, French and Spanish', 'o', 'mac', 3, 0, 'Writing sentence 12 of 46', 'work', 'Writing'], ['Pay by card without a network', 'g', 'studio', 4, 0, 'Reading how the reader keeps payments', 'work', 'Reading'], ['Letters to print', 'd', 'office', 5, 0, 'Thinking', 'work', 'Thinking'], ['Photos for the stall', 'a', 'studio', 6, 0, 'Cutting out photo 4 of 9', 'work', 'Working']])),
}
