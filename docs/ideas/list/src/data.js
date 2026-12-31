// Made-up sessions of a made-up shop. The first number says from which scene on a session is there: 1, 8, 25 or 60.
// They stand in the order in which the person began them, the newest first. The last number: so many minutes ago something came.
const COMPUTERS = { here: { name: 'MacBook Pro', nick: 'MacBook', is: 'macbook' }, cellar: { name: 'Cellar', nick: 'Cellar', is: 'server' }, studio: { name: 'Studio', nick: 'Studio', is: 'studio' } }
const GROUPS = { d: 'Default', w: 'This week', c: 'Customers', i: 'Ideas' }
const TEXT = [
  [8, 'till', 'Receipt one cent off', 'Shop', 'here', 'd', 'asks', 3, 'May I change the till too?'],
  [25, 'stock', 'Count the stock in the cellar', 'Shop', 'cellar', 'd', 'work', 31, 'Counting jar 208 of 412', { helpers: 2 }],
  [8, 'letter', 'Letter to all customers', 'Shop', 'here', 'd', 'work', 4, 'Writing letter.md'],
  [60, 'thanks', 'Thank-you cards', 'Shop', 'here', 'd', 'rests', 190, 'Three drafts are in the folder'],
  [8, 'prices', 'Prices for the summer', 'Shop', 'here', 'd', 'new', 6, 'All 34 prices are in the page'],
  [25, 'hours', 'Opening hours for the spring and the summer in all three shops', 'Website', 'here', 'd', 'rests', 25, 'The new hours are on every page', { asked: 'Put the opening hours for the spring and the summer on every page, for all three shops' }],
  [8, 'form', 'Order form on the phone', 'Website', 'here', 'd', 'work', 12, 'Trying the form at 390 wide', { helpers: 4, wrote: '+128 \u221240 in 3 files' }],
  [60, 'cookies', 'Fewer questions about cookies', 'Website', 'here', 'd', 'new', 52, 'One question is left, and it is short'],
  [8, 'photos', 'Photos for the catalogue', 'Shop', 'studio', 'd', 'rests', 40, '40 photos without a background'],
  [1, 'labels', 'Labels for the honey jars', 'Shop', 'here', 'd', 'rests', 120, '14 labels are ready to print'],
  [60, 'jars', 'Order 600 new jars', 'Shop', 'cellar', 'd', 'asks', 34, 'Order them for 312.00?'],
  [8, 'invoices', 'Send the invoices', 'Accounts', 'cellar', 'd', 'wrong', 18, 'No room left on the disk'],
  [8, 'market', 'Plan for the spring market', 'Market', 'here', 'd', 'rests', 130, 'The plan has nine steps', { pinned: true }],
  [25, 'bees', 'Page about the bees', 'Website', 'here', 'd', 'rests', 300, 'Two pictures are still missing', { unsent: true }],
  [60, 'speed', 'Start page loads slowly on the phone', 'Website', 'here', 'd', 'work', 9, 'Measuring the first page', { helpers: 3 }],
  [60, 'sitemap', 'Pages that nobody links to', 'Website', 'cellar', 'd', 'rests', 420, 'Eleven pages, all readable'],
  [60, 'fonts', 'Letters on the start page', 'Website', 'studio', 'd', 'rests', 460, 'Two sizes instead of five'],
  [25, 'refund', 'Refund for order 4127', 'Accounts', 'here', 'w', 'asks', 22, 'Pay back 18.40 to the same card?'],
  [25, 'route', 'Route for the delivery van', 'Shop', 'here', 'w', 'work', 2, 'Comparing two ways around the bridge'],
  [60, 'keys', 'Who has a key to the shop', 'Shop', 'here', 'w', 'rests', 200, 'Five people, one key is missing'],
  [25, 'bank', 'Match the bank with the books', 'Accounts', 'cellar', 'w', 'work', 47, 'Reading page 6 of 11'],
  [25, 'news', 'News for the spring', 'Shop', 'here', 'w', 'new', 48, 'The letter is 210 words long'],
  [60, 'rota', 'Who works when in April', 'Shop', 'here', 'w', 'wrong', 65, 'The calendar did not answer'],
  [60, 'print', 'Print the signs for the stall', 'Market', 'studio', 'w', 'rests', 240, 'Six signs, all on one sheet'],
  [25, 'tax', 'Tax for the last quarter', 'Accounts', 'cellar', 'w', 'limit', 33, 'Until 14:20'],
  [60, 'meter', 'Read the meters', 'Accounts', 'cellar', 'w', 'rests', 500, 'All four are written down'],
  [60, 'cooling', 'The fridge is too warm', 'Shop', 'cellar', 'w', 'work', 14, 'Reading the last 24 hours'],
  [60, 'flyer', 'Flyer for the market', 'Market', 'studio', 'w', 'rests', 700, 'The green one is the clearer one'],
  [25, 'supplier', 'Answer the glass supplier', 'Shop', 'here', 'c', 'waits', 75, 'Waits for Prices for wholesale'],
  [25, 'returns', 'Returns of last month', 'Accounts', 'here', 'c', 'rests', 380, '31 returns, most of them broken lids', { halted: true }],
  [60, 'cafe', 'Offer for the café on the corner', 'Shop', 'here', 'c', 'asks', 90, 'Ten or fifteen percent less?', { answers: ['Ten', 'Fifteen'] }],
  [60, 'hotel', 'Breakfast honey for the hotel', 'Shop', 'here', 'c', 'work', 21, 'Working out the price for 80 rooms'],
  [25, 'wholesale', 'Prices for wholesale', 'Accounts', 'cellar', 'c', 'rests', 640, 'A table with four steps'],
  [60, 'reviews', 'What people write about us', 'Website', 'here', 'c', 'new', 110, '46 reviews, two of them need an answer'],
  [60, 'school', 'Visit of the school class', 'Market', 'here', 'c', 'rests', 820, '24 children on the 14th'],
  [60, 'late', 'Three letters that came late', 'Accounts', 'cellar', 'c', 'rests', 900, 'All three were sent on time'],
  [60, 'newsletter', 'Who still reads the newsletter', 'Website', 'cellar', 'c', 'rests', 960, '612 of 1,480'],
  [60, 'lost', 'The parcel that never came', 'Shop', 'here', 'c', 'rests', 1100, 'It lies at the post office'],
  [60, 'names2', 'Names on the gift cards', 'Shop', 'studio', 'c', 'rests', 1200, 'Twelve names, none twice'],
  [25, 'gift', 'Gift boxes', 'Shop', 'studio', 'i', 'rests', 1500, 'Three sizes fit all jars'],
  [25, 'words', 'Shorter words at the checkout', 'Website', 'here', 'i', 'new', 58, '46 sentences are now 31'],
  [25, 'map', 'Map to the stall', 'Market', 'here', 'i', 'rests', 1460, 'The map loads at once'],
  [25, 'search', 'Search finds nothing', 'Website', 'here', 'i', 'rests', 1480, 'It looks in the texts as well now'],
  [60, 'winter', 'What sells in winter', 'Shop', 'cellar', 'i', 'work', 5, 'Reading three winters', { helpers: 7 }],
  [60, 'tea', 'Tea beside the honey', 'Shop', 'here', 'i', 'rests', 1700, 'Four teas would fit'],
  [60, 'garden', 'A garden behind the shop', 'Market', 'here', 'i', 'rests', 1900, 'A drawing with two beds'],
  [60, 'voice', 'Orders by phone', 'Website', 'here', 'i', 'rests', 2100, 'About nine calls a day'],
  [60, 'box', 'A box that comes every month', 'Shop', 'here', 'i', 'rests', 2300, 'Break even at 41 people'],
  [60, 'film', 'A film of the hives', 'Market', 'studio', 'i', 'rests', 2600, 'Two minutes, without a voice'],
  [60, 'sweden', 'Sending to Sweden', 'Accounts', 'cellar', 'i', 'rests', 2900, 'Eight days, 14.20 a parcel'],
  [60, 'wax', 'Candles from our own wax', 'Shop', 'here', 'i', 'rests', 3100, 'Enough wax for 60'],
  [60, 'award', 'The prize for small shops', 'Accounts', 'here', 'i', 'rests', 3300, 'The form has nine questions'],
  [60, 'colour', 'A calmer green', 'Website', 'studio', 'i', 'rests', 3500, 'Easier to read in the sun'],
  [60, 'kids', 'A page for children', 'Website', 'here', 'i', 'rests', 3700, 'Five short stories'],
  [60, 'swap', 'Bring back empty jars', 'Shop', 'here', 'i', 'rests', 4100, 'Ten cents for each jar'],
  [60, 'quiz', 'A quiz about bees', 'Website', 'here', 'i', 'rests', 4300, 'Twelve questions'],
  [60, 'radio', 'A minute on the radio', 'Market', 'here', 'i', 'rests', 4600, '150 words'],
  [60, 'stall2', 'A second stall', 'Market', 'cellar', 'i', 'rests', 5200, 'Only on Saturdays'],
  [60, 'smell', 'Honey that smells of lime', 'Shop', 'here', 'i', 'rests', 5600, 'Best in the first week of July'],
  [60, 'book', 'A small book of recipes', 'Shop', 'here', 'i', 'rests', 6000, '32 recipes are written'],
]
const SETTLED = [[8, 'names', 'Names for the new jars', 'Shop', 'here', 2900], [8, 'sign', 'Sign over the door', 'Shop', 'studio', 4300], [8, 'stall', 'Table for the stall', 'Market', 'here', 5800], [25, 'bags', 'Paper bags', 'Shop', 'cellar', 7300], [25, 'faq', 'What people ask most', 'Website', 'here', 8700], [25, 'lamp', 'Light over the shelf', 'Shop', 'studio', 10200], [60, 'van', 'Papers for the van', 'Accounts', 'here', 11600], [60, 'rent', 'The rent went up', 'Accounts', 'cellar', 13000]]
const HELPS = [['spark', 0, 'Fields on the phone', 'Testing'], ['orbit', 1, 'Pay by card', 'Reading'], ['wave', 3, 'Words of the form', 'Writing'], ['sun', 2, 'Letters after the order', 'Thinking'], ['bloom', 4, 'Last winter', 'Reading'], ['star', 5, 'The winter before', 'Reading'], ['gem', 6, 'One table of all', 'Waiting']]
const MIN = 60000
const born = performance.now(), now = () => 1e9 * 1800 + (S.still ? 0 : performance.now() - born)
const NEXT = 1e6
const world = many => {
  const all = TEXT.map(([from, id, name, project, on, group, st, ago, says, more = {}], n) => ({ from, id, name, project, on, group: many < 25 ? 'd' : group, st, made: TEXT.length - n, at: now() - ago * MIN, says, answers: ['Yes', 'No'], helpers: 0, pinned: false, front: id === (many < 8 ? 'labels' : 'letter'), ...more })).filter(it => it.from <= many)
  return { all, settled: SETTLED.filter(it => it[0] <= many).map(([, id, name, project, on, ago], n) => ({ id, name, project, on, group: 'd', st: 'settled', made: -n, at: now() - ago * MIN, says: 'Done', helpers: 0 })), away: { studio: now() - 40 * MIN } }
}

// One session through its whole life, step by step. It is new, so it stands on top, and it stays there.
const HERO = 'cards', hero = () => of(HERO), sets = more => Object.assign(hero(), { at: now(), ...more })
const goesTo = id => [...W.all, ...W.settled].forEach(it => it.front = it.id === id)
const STEPS = [
  { says: 'You begin a session', does: () => W.all.unshift({ id: HERO, name: 'Cards for the spring tasting', project: 'Market', on: 'here', group: 'd', st: 'work', made: NEXT, at: now(), says: 'Reading the list of guests', answers: ['Yes', 'No'], helpers: 0, pinned: false, front: false }) },
  { says: 'It gets help', does: () => sets({ helpers: 2, says: 'Drawing two cards', at: hero().at }) },
  { says: 'It asks', does: () => sets({ st: 'asks', says: 'The card is small. May I leave out the address and keep the map?' }) },
  { says: 'You press its row', does: () => goesTo(HERO) },
  { says: 'You answer in its talk', does: () => sets({ st: 'work', says: 'Leaving out the address' }) },
  { says: 'You go elsewhere, and it fails', does: () => { goesTo('letter'); sets({ st: 'wrong', helpers: 0, says: 'The printer did not answer' }) } },
  { says: 'You say: once more', does: () => sets({ st: 'work', says: 'Printing the cards' }) },
  { says: 'It is done', does: () => sets({ st: 'new', says: 'All 24 cards are printed' }) },
  { says: 'You read it', does: () => { hero().st = 'rests'; goesTo(HERO) } },
  { says: 'You settle it', does: () => settles(HERO) },
]
