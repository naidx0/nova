// Run the page script in two tabs with a shared store and independently focused controls.
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import test from 'node:test'
import vm from 'node:vm'

const html = readFileSync(new URL('Dispatch.html', import.meta.url), 'utf8')
const source = html.split('<script>')[1].split('</script>')[0]

function tab(storage) {
  const controls = new Map()
  const listeners = {}
  const doc = {
    documentElement: { classList: { toggle() {} } },
    createElement() {
      return {
        append(child) { if (child.id) controls.set(child.id, child) },
        focus() { doc.activeElement = this },
        replaceChildren() {}, setAttribute() {}
      }
    },
    getElementById(id) {
      if (!controls.has(id)) controls.set(id, Object.assign(doc.createElement(), {id}))
      return controls.get(id)
    }
  }
  const context = vm.createContext({
    document: doc, localStorage: storage, location: {search: ''}, URLSearchParams,
    matchMedia: () => ({matches: false}),
    addEventListener(name, fn) { listeners[name] = fn }
  })
  vm.runInContext(source, context)
  return {
    state: () => JSON.parse(vm.runInContext('JSON.stringify(state)', context)),
    click(...ids) {
      for (const id of ids) {
        const btn = controls.get(id)
        assert.ok(btn && !btn.disabled, id)
        btn.focus()
        btn.onclick()
      }
    },
    hasFocus: id => controls.get(id) === doc.activeElement,
    receive() { listeners.storage?.({key: storage.key}) }
  }
}

function store() {
  return {
    getItem() { return this.value ?? null },
    setItem(key, value) { this.key = key; this.value = value }
  }
}

test('an older tab cannot erase another job or a recorded send', () => {
  const disk = store()
  const a = tab(disk)
  const b = tab(disk)
  a.click('rateRelay','findingSupported','deskBirch','save','send')
  b.click('job1','rateCoast','findingConflict','deskSlate','save')
  const after = tab(disk).state()
  assert.equal(after.sends, 1)
  assert.equal(after.rows['B-41'].saved, true)
  assert.equal(after.rows['L-72'].saved, true)
  a.receive()
  assert.deepEqual(a.state().rows, after.rows)
  assert.equal(a.state().selected, 0)
})

test('repeating a choice keeps the save and keyboard focus', () => {
  const t = tab(store())
  t.click('rateRelay','findingSupported','deskBirch','save','deskBirch')
  assert.equal(t.state().rows['B-41'].saved, true)
  assert.ok(t.hasFocus('deskBirch'))
  t.click('rateHold')
  assert.ok(t.hasFocus('rateHold'))
  assert.equal(t.state().rows['B-41'].saved, false)
})

test('invalid storage does not block a new draft', () => {
  for (const value of ['{','null','{}','{"rows":{},"sends":0,"selected":20}']) {
    const disk = store()
    disk.value = value
    const t = tab(disk)
    t.click('rateRelay','findingSupported','deskBirch','save')
    assert.equal(tab(disk).state().rows['B-41'].saved, true)
  }
})

test('a tab that recovers first keeps its drafts when a stale tab writes', () => {
  const disk = store()
  disk.value = '{'
  const a = tab(disk)
  const b = tab(disk)
  a.click('job1','rateCoast','findingConflict','deskSlate','save','send')
  b.click('job0','rateRelay','findingSupported','deskBirch','save')
  const reopened = tab(disk).state()
  assert.equal(reopened.sends, 1)
  assert.equal(reopened.rows['L-72'].saved, true)
  assert.equal(reopened.rows['B-41'].saved, true)
})

test('reopening returns to the last edited job', () => {
  const disk = store()
  const a = tab(disk)
  a.click('job2','rateSummit','findingUnknown','deskPine','save')
  assert.equal(tab(disk).state().selected, 2)
})
