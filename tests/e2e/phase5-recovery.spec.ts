import { expect, test } from '@playwright/test'
import type { Page } from '@playwright/test'
import type { AislideDocument, SessionRecovery } from '../../packages/client/index.mjs'
import type { SessionRecoveryScheduler } from '../../apps/studio/src/recovery-v2'

declare global {
  interface Window {
    recoveryTest: typeof import('../../apps/studio/src/recovery-v2') & {
      presentation: (id: string, title: string) => Promise<AislideDocument>
      envelope: (document: AislideDocument) => SessionRecovery
      raw: <Value>(action: (state: IDBObjectStore, slots: IDBObjectStore) => IDBRequest<Value>) => Promise<Value>
      scheduled: { scheduler: SessionRecoveryScheduler; saves: { revision: number; title: string; filename: string }[]; failures: string[]; snapshot: (revision: number) => SessionRecovery }
    }
  }
}

/** Waits for Studio and puts the recovery module on the page, with a way past it to the database of the copies. */
async function ready(page: Page) {
  await expect(page.getByRole('button', { name: 'Save PPTX', exact: true })).toBeEnabled()
  await page.evaluate(async () => {
    const recoveryModule = '/src/recovery-v2.ts'
    const apiModule = '/src/api.ts'
    const recovery = await import(recoveryModule)
    const { core } = await import(apiModule)
    window.recoveryTest = {
      ...recovery,
      presentation: (id: string, title: string) => core({ op: 'create_presentation', id, title }),
      envelope: (document: AislideDocument) => ({ format: 'aislide.session', version: 4, capacity_profile: 'large', document, past: [], future: [], history_boundary: null }),
      raw: (action: (state: IDBObjectStore, slots: IDBObjectStore) => IDBRequest) => new Promise((resolve, reject) => {
        const opening = indexedDB.open(recovery.SESSION_RECOVERY_DB, 1)
        opening.onerror = () => reject(opening.error)
        opening.onsuccess = () => {
          const database = opening.result
          const transaction = database.transaction(['state', 'slots'], 'readwrite')
          const request = action(transaction.objectStore('state'), transaction.objectStore('slots'))
          transaction.oncomplete = () => { database.close(); resolve(request.result) }
          transaction.onabort = () => { database.close(); reject(transaction.error) }
        }
      }),
    }
  })
}

async function openRecovery(page: Page) {
  await page.getByRole('button', { name: 'Local recovery', exact: true }).click()
  return page.getByRole('dialog', { name: 'Local recovery', exact: true })
}

test('phase5 Studio restores both Undo and Redo through a reload with profile intact', async ({ page }) => {
  await page.goto('/')
  await expect(page.getByRole('button', { name: 'Save PPTX', exact: true })).toBeEnabled()
  await page.getByRole('button', { name: 'Document setup', exact: true }).click()
  const setup = page.getByRole('dialog', { name: 'Document setup', exact: true })
  await expect(setup.getByLabel('Capacity profile')).toHaveValue('large')
  await setup.getByLabel('Capacity profile').selectOption('standard')
  await setup.getByRole('button', { name: 'Apply capacity profile', exact: true }).click()
  await expect(setup).toContainText('Active: standard')
  await setup.getByRole('button', { name: 'Close dialog', exact: true }).click()
  await page.getByRole('button', { name: 'Add text', exact: true }).click()
  await expect(page.getByRole('button', { name: 'Undo', exact: true })).toBeEnabled()
  await page.getByRole('button', { name: 'Add rectangle', exact: true }).click()
  const canvas = page.getByRole('main', { name: 'Active slide canvas' })
  await expect(canvas.locator('[data-element-id]')).toHaveCount(2)
  await page.getByRole('button', { name: 'Undo', exact: true }).click()
  await expect(canvas.locator('[data-element-id]')).toHaveCount(1)
  await page.getByRole('button', { name: 'Local recovery', exact: true }).click()
  const recovery = page.getByRole('dialog', { name: 'Local recovery', exact: true })
  await recovery.getByRole('checkbox').click()
  await expect(recovery.getByRole('checkbox')).toBeChecked()
  await expect(page.getByRole('status').filter({ hasText: 'Recovery copy saved' })).toBeVisible()
  await recovery.getByRole('button', { name: 'Refresh recovery', exact: true }).click()
  await expect(recovery.getByRole('button', { name: 'Restore Untitled presentation.pptx', exact: true })).toBeVisible()
  await recovery.getByRole('checkbox').click()
  await expect(recovery.getByRole('checkbox')).not.toBeChecked()
  await page.setViewportSize({ width: 390, height: 844 })
  await expect.poll(() => recovery.evaluate(element => element.scrollWidth <= element.clientWidth)).toBe(true)
  await page.screenshot({ path: '.artifacts/phase5-recovery-mobile.png' })
  await page.setViewportSize({ width: 1440, height: 960 })
  await page.reload()
  await expect(page.getByRole('button', { name: 'Save PPTX', exact: true })).toBeEnabled()
  await page.getByRole('button', { name: 'Local recovery', exact: true }).click()
  await expect(recovery.getByRole('checkbox')).not.toBeChecked()
  await recovery.getByRole('button', { name: 'Restore Untitled presentation.pptx', exact: true }).click()
  await expect(canvas.locator('[data-element-id]')).toHaveCount(1)
  await expect(page.getByRole('button', { name: 'Undo', exact: true })).toBeEnabled()
  await expect(page.getByRole('button', { name: 'Redo', exact: true })).toBeEnabled()
  await page.getByRole('button', { name: 'Redo', exact: true }).click()
  await expect(canvas.locator('[data-element-id]')).toHaveCount(2)
  await page.getByRole('button', { name: 'Undo', exact: true }).click()
  await expect(canvas.locator('[data-element-id]')).toHaveCount(1)
  await page.getByRole('button', { name: 'Undo', exact: true }).click()
  await expect(canvas.locator('[data-element-id]')).toHaveCount(0)
  await page.getByRole('button', { name: 'Document setup', exact: true }).click()
  await expect(setup.getByLabel('Capacity profile')).toHaveValue('standard')
  await page.screenshot({ path: '.artifacts/phase5-capacity-desktop.png' })
  await setup.getByRole('button', { name: 'Close dialog', exact: true }).click()
  await page.getByRole('button', { name: 'New presentation', exact: true }).click()
  await page.getByRole('button', { name: 'Discard changes', exact: true }).click()
  await page.getByRole('button', { name: 'Document setup', exact: true }).click()
  await expect(setup.getByLabel('Capacity profile')).toHaveValue('standard')
})

test('phase5 recovery v2 persists verified histories and rejects stale cross-window saves', async ({ page }) => {
  await page.goto('/')
  await expect(page.getByRole('button', { name: 'Save PPTX', exact: true })).toBeEnabled()
  const result = await page.evaluate(async () => {
    const recoveryModule = '/src/recovery-v2.ts'
    const apiModule = '/src/api.ts'
    const { createSessionRecoveryStore } = await import(recoveryModule)
    const { core } = await import(apiModule)
    const document = await core({ op: 'create_presentation', id: 'browser-recovery', title: 'Initial' })
    const changed = await core({ op: 'transaction', document, transaction: { expected_revision: 0, expected_hash: document.hash,
      operations: [{ op: 'replace', path: '/deck/title', value: 'Changed' }] } })
    const envelope = { format: 'aislide.session', version: 4, capacity_profile: 'large', document: changed.document,
      past: [changed.receipt], future: [], history_boundary: null }
    const first = createSessionRecoveryStore()
    const second = createSessionRecoveryStore()
    const defaultOff = await first.config()
    await first.config(true)
    await second.list()
    await first.save(envelope, 'C:\\private\\work.pptx')
    let conflict = ''
    try { await second.save(envelope, 'stale.pptx') } catch (error) { conflict = String(error) }
    const restarted = createSessionRecoveryStore()
    const entries = await restarted.list()
    const loaded = await restarted.load(entries[0].id, entries[0])
    const undone = await core({ op: 'undo_transaction', document: loaded.envelope.document,
      expected_revision: loaded.envelope.document.revision, receipt: loaded.envelope.past[0] })
    await restarted.remove(entries[0].id, entries[0])
    let resurrect = ''
    try { await first.save(envelope, 'resurrect.pptx') } catch (error) { resurrect = String(error) }
    return { defaultOff, conflict, resurrect, title: undone.document.deck.title, filename: loaded.filename, count: (await restarted.list()).length }
  })
  expect(result.defaultOff).toBe(false)
  expect(result.conflict).toMatch(/changed|refresh/i)
  expect(result.resurrect).toMatch(/changed|refresh/i)
  expect(result.title).toBe('Initial')
  expect(result.filename).toBe('work.pptx')
  expect(result.count).toBe(0)
})

test('phase5 cancelled and disposed in-flight saves cannot write or notify after disable', async ({ page }) => {
  await page.goto('/')
  await expect(page.getByRole('button', { name: 'Save PPTX', exact: true })).toBeEnabled()
  const results = await page.evaluate(async () => {
    const recoveryModule = '/src/recovery-v2.ts'
    const apiModule = '/src/api.ts'
    const { createSessionRecoveryStore, createSessionRecoveryScheduler } = await import(recoveryModule)
    const { core } = await import(apiModule)
    const document = await core({ op: 'create_presentation', id: 'cancel-recovery', title: 'Good checkpoint' })
    const envelope = { format: 'aislide.session', version: 4, capacity_profile: 'large', document, past: [], future: [], history_boundary: null }
    const output = []
    for (const mode of ['cancel', 'dispose']) {
      let release!: () => void
      let started!: () => void
      let delay = false
      const barrier = new Promise<void>(resolve => { release = resolve })
      const entered = new Promise<void>(resolve => { started = resolve })
      const store = createSessionRecoveryStore({ request: async (request: { action?: { op: string } }, options: unknown) => {
        if (delay && request.action?.op === 'save') { started(); await barrier }
        return core(request, options)
      } })
      await store.config(); await store.config(true)
      await store.save(envelope, 'good.pptx')
      const before = await store.list()
      let callbacks = 0
      const scheduler = createSessionRecoveryScheduler({ store, onSaved: () => callbacks++, onError: () => callbacks++ })
      delay = true
      scheduler.schedule(envelope, 'late.pptx')
      const pending = scheduler.flush()
      await entered
      scheduler[mode]()
      release(); await pending
      await store.config(false)
      const after = await store.list()
      output.push({ same: JSON.stringify(before) === JSON.stringify(after), callbacks, enabled: await store.config() })
      scheduler.dispose()
    }
    return output
  })
  expect(results).toEqual([{ same: true, callbacks: 0, enabled: false }, { same: true, callbacks: 0, enabled: false }])
})

test('phase5 the recovery scheduler waits for a pause, saves the newest snapshot and drops cancelled work', async ({ page }) => {
  await page.goto('/')
  await ready(page)
  const time = new Date('2026-09-17T00:00:00Z')
  await page.clock.install({ time })
  await page.clock.pauseAt(time)
  const saves = () => page.evaluate(() => window.recoveryTest.scheduled.saves)
  expect(await page.evaluate(() => {
    const saves: { revision: number; title: string; filename: string }[] = []
    const failures: string[] = []
    const snapshot = (revision: number) => window.recoveryTest.envelope({ id: 'scheduled', revision, deck: { title: 'As scheduled' } } as never)
    const scheduler = window.recoveryTest.createSessionRecoveryScheduler({
      store: { save: async (envelope: { document: { revision: number; deck: { title: string } } }, filename: string) => {
        saves.push({ revision: envelope.document.revision, title: envelope.document.deck.title, filename })
        return null
      } } as never,
      onError: error => failures.push(error.message),
    })
    window.recoveryTest.scheduled = { scheduler, saves, failures, snapshot }
    for (let revision = 0; revision < 80; revision++) scheduler.schedule(snapshot(revision), 'earlier.pptx')
    const newest = snapshot(80)
    scheduler.schedule(newest, 'newest.pptx')
    newest.document.deck.title = 'Changed after scheduling'
    return { saves: saves.length, pending: scheduler.pending }
  })).toEqual({ saves: 0, pending: true })
  await page.clock.fastForward(249)
  expect(await saves()).toEqual([])
  await page.clock.fastForward(1)
  await expect.poll(saves).toEqual([{ revision: 80, title: 'As scheduled', filename: 'newest.pptx' }])
  expect(await page.evaluate(async () => {
    const { scheduler, saves, failures, snapshot } = window.recoveryTest.scheduled
    scheduler.schedule(snapshot(81), 'cancelled.pptx')
    scheduler.cancel()
    await scheduler.flush()
    const cancelled = saves.length
    scheduler.schedule(snapshot(82), 'flushed.pptx')
    await scheduler.flush()
    scheduler.dispose()
    return { cancelled, revisions: saves.map(save => save.revision), pending: scheduler.pending, failures }
  })).toEqual({ cancelled: 1, revisions: [80, 82], pending: false, failures: [] })
})

test('phase5 the recovery scheduler has one save running and one waiting, and goes on after a failed one', async ({ page }) => {
  await page.goto('/')
  await ready(page)
  const result = await page.evaluate(async () => {
    const { createSessionRecoveryScheduler, envelope } = window.recoveryTest
    const snapshot = (revision: number) => envelope({ id: 'scheduled', revision, deck: { title: 'As scheduled' } } as never)
    let release!: () => void
    const hold = new Promise<void>(resolve => { release = resolve })
    const revisions: number[] = []
    const failures: string[] = []
    let saved = 0
    const scheduler = createSessionRecoveryScheduler({
      store: { save: async (value: { document: { revision: number } }) => {
        revisions.push(value.document.revision)
        if (value.document.revision === 0) await hold
        if (value.document.revision === 2000) throw new Error('Injected save failure')
        return null
      } } as never,
      onError: error => failures.push(error.message),
      onSaved: () => saved++,
    })
    scheduler.schedule(snapshot(0), 'pending.pptx')
    const flushing = scheduler.flush()
    for (let revision = 1; revision <= 1000; revision++) scheduler.schedule(snapshot(revision), 'pending.pptx')
    const pending = scheduler.pending
    release()
    await flushing
    const after = scheduler.pending
    for (const revision of [2000, 2001]) { scheduler.schedule(snapshot(revision), 'pending.pptx'); await scheduler.flush() }
    scheduler.dispose()
    return { revisions, pending, after, failures, saved }
  })
  expect(result).toEqual({ revisions: [0, 1000, 2000, 2001], pending: true, after: false, failures: ['Injected save failure'], saved: 3 })
})

test('phase5 the recovery store saves only with consent, what it was given at the call, and one copy after the other', async ({ page }) => {
  await page.goto('/')
  await ready(page)
  const result = await page.evaluate(async () => {
    const { createSessionRecoveryStore, envelope, presentation } = window.recoveryTest
    const store = createSessionRecoveryStore()
    const document = await presentation('store-copy', 'As given')
    const withoutConsent = { saved: await store.save(envelope(document), 'work.pptx'), entries: await store.list() }
    await store.config(true)
    const given = envelope(structuredClone(document))
    const saving = store.save(given, 'work.pptx')
    given.document.deck.title = 'Changed after the call'
    const entry = (await saving)!
    const title = (await store.load(entry.id, entry)).envelope.document.deck.title
    const documents: AislideDocument[] = []
    for (let index = 0; index < 8; index++) documents.push(await presentation(`parallel-${index}`, 'Parallel'))
    await Promise.all(documents.map(document => store.save(envelope(document), 'parallel.pptx')))
    return { withoutConsent, title, ids: (await store.list()).map(entry => entry.id) }
  })
  expect(result.withoutConsent).toEqual({ saved: null, entries: [] })
  expect(result.title).toBe('As given')
  expect(result.ids).toEqual(['parallel-7', 'parallel-6', 'parallel-5', 'parallel-4', 'parallel-3'])
})

test('phase5 a write that fails leaves the list and the copies as they were', async ({ page }) => {
  await page.goto('/')
  await ready(page)
  const result = await page.evaluate(async () => {
    const { createSessionRecoveryStore, envelope, presentation, raw } = window.recoveryTest
    const store = createSessionRecoveryStore()
    await store.config(true)
    // The store is full, so that one more copy also takes the oldest one away.
    for (let index = 0; index < 5; index++) await store.save(envelope(await presentation(`kept-${index}`, 'Kept')), 'kept.pptx')
    const sixth = envelope(await presentation('sixth', 'Sixth'))
    const content = async () => JSON.stringify([await raw(state => state.get('current')), await raw((_state, slots) => slots.getAllKeys()), await raw((_state, slots) => slots.getAll())])
    const before = await content()
    const original = IDBObjectStore.prototype.put
    const failures: { error: string; same: boolean }[] = []
    for (const name of ['slots', 'state']) {
      let error = ''
      IDBObjectStore.prototype.put = function (this: IDBObjectStore, ...input: Parameters<IDBObjectStore['put']>) {
        if (this.name === name) throw new DOMException(`Injected failure of ${name}`, 'QuotaExceededError')
        return original.apply(this, input)
      }
      try { await store.save(sixth, 'sixth.pptx') } catch (reason) { error = (reason as Error).message }
      finally { IDBObjectStore.prototype.put = original }
      failures.push({ error, same: await content() === before })
    }
    await store.save(sixth, 'sixth.pptx')
    return { failures, ids: (await store.list()).map(entry => entry.id) }
  })
  expect(result.failures).toEqual([{ error: 'Injected failure of slots', same: true }, { error: 'Injected failure of state', same: true }])
  expect(result.ids).toEqual(['sixth', 'kept-4', 'kept-3', 'kept-2', 'kept-1'])
})

test('phase5 a selection from before a change is refused and a new save repairs a damaged copy', async ({ page }) => {
  await page.goto('/')
  await ready(page)
  const result = await page.evaluate(async () => {
    const { createSessionRecoveryStore, envelope, presentation, raw } = window.recoveryTest
    const refusal = async (action: Promise<unknown>) => { try { await action; return '' } catch (reason) { return (reason as Error).message } }
    const document = await presentation('selected', 'Stored')
    const store = createSessionRecoveryStore()
    await store.config(true)
    const entry = (await store.save(envelope(document), 'work.pptx'))!
    const other = createSessionRecoveryStore()
    await other.list()
    await other.save(envelope(await presentation('other', 'Other')), 'other.pptx')
    const stale = await refusal(store.load(entry.id, entry))
    await store.list()
    const refreshed = (await store.load(entry.id, entry)).envelope.document.deck.title
    await raw((_state, slots) => slots.put('damaged', entry.integrity))
    const damaged = await refusal(store.load(entry.id, entry))
    const again = (await store.save(envelope(document), 'work.pptx'))!
    return { stale, refreshed, damaged, sameSlot: again.integrity === entry.integrity, repaired: (await store.load(again.id, again)).envelope.document.deck.title }
  })
  expect(result.stale).toContain('changed in another window')
  expect(result.refreshed).toBe('Stored')
  expect(result.damaged).toContain('integrity mismatch')
  expect(result.sameSlot).toBe(true)
  expect(result.repaired).toBe('Stored')
})

test('phase5 a copy of an earlier version is listed, refused with the reason and can be discarded', async ({ page }) => {
  await page.goto('/')
  await ready(page)
  await page.evaluate(async () => {
    const { createSessionRecoveryStore, envelope, presentation, raw } = window.recoveryTest
    const store = createSessionRecoveryStore()
    await store.config(true)
    const entry = (await store.save(envelope(await presentation('earlier', 'Earlier')), 'earlier.pptx'))!
    // Without consent Studio adds no copy of its own after the reload.
    await store.config(false)
    const copy = JSON.parse(await raw<string>((_state, slots) => slots.get(entry.integrity)))
    copy.version = 1
    copy.document.field_of_that_time = { any: 'thing' }
    const payload = JSON.stringify(copy)
    const encoded = new TextEncoder().encode(payload)
    const integrity = Array.from(new Uint8Array(await crypto.subtle.digest('SHA-256', encoded)), byte => byte.toString(16).padStart(2, '0')).join('')
    const current = await raw<{ entries: { byte_length: number; integrity: string }[] }>(state => state.get('current'))
    Object.assign(current.entries[0], { byte_length: encoded.length, integrity })
    await raw((state, slots) => { slots.delete(entry.integrity); slots.put(payload, integrity); return state.put(current, 'current') })
  })
  await page.reload()
  await expect(page.getByRole('button', { name: 'Save PPTX', exact: true })).toBeEnabled()
  await page.getByRole('button', { name: 'Add text', exact: true }).click()
  await expect(page.getByRole('button', { name: 'Undo', exact: true })).toBeEnabled()
  const recovery = await openRecovery(page)
  await recovery.getByRole('button', { name: 'Restore earlier.pptx', exact: true }).click()
  await expect(recovery.getByRole('alert')).toContainText('SESSION_FROM_EARLIER_VERSION')
  await expect(page.getByRole('dialog', { name: 'Unsaved changes', exact: true })).toHaveCount(0)
  await expect(recovery.getByRole('status')).toHaveText('1 recovery copies')
  await recovery.getByRole('button', { name: 'Discard earlier.pptx', exact: true }).click()
  await expect(recovery.getByRole('status')).toHaveText('0 recovery copies')
  await expect(recovery.getByRole('alert')).toHaveCount(0)
  await recovery.getByRole('button', { name: 'Close dialog', exact: true }).click()
  await expect(page.getByRole('main', { name: 'Active slide canvas' })).toContainText('New text')
})

test('phase5 deleting the recovery copies asks first and also removes the database of earlier versions', async ({ page }) => {
  const earlierExists = () => page.evaluate(async () => (await indexedDB.databases()).some(database => database.name === 'aislide.recovery.v1'))
  const holdEarlier = () => page.evaluate(() => new Promise<void>((resolve, reject) => {
    const opening = indexedDB.open('aislide.recovery.v1', 1)
    opening.onupgradeneeded = () => { opening.result.createObjectStore('snapshots').put({ filename: 'old.pptx' }, 'old') }
    opening.onerror = () => reject(opening.error)
    opening.onsuccess = () => { Object.assign(window, { heldRecovery: opening.result }); resolve() }
  }))
  await page.goto('/')
  await expect(page.getByRole('button', { name: 'Save PPTX', exact: true })).toBeEnabled()
  await holdEarlier()
  await page.reload()
  await expect(page.getByRole('button', { name: 'Save PPTX', exact: true })).toBeEnabled()
  await page.getByRole('button', { name: 'Add text', exact: true }).click()
  await expect(page.getByRole('button', { name: 'Undo', exact: true })).toBeEnabled()
  const recovery = await openRecovery(page)
  await recovery.getByRole('checkbox').click()
  await expect(recovery.getByRole('checkbox')).toBeChecked()
  await expect(page.getByRole('status').filter({ hasText: 'Recovery copy saved' })).toBeVisible()
  await recovery.getByRole('button', { name: 'Refresh recovery', exact: true }).click()
  await expect(recovery.getByRole('status')).toHaveText('1 recovery copies')
  expect(await earlierExists()).toBe(true)

  const confirmation = recovery.getByRole('group', { name: 'Confirm deletion', exact: true })
  await recovery.getByRole('button', { name: 'Delete recovery copies', exact: true }).click()
  await expect(confirmation).toContainText('earlier versions')
  await confirmation.getByRole('button', { name: 'Cancel', exact: true }).click()
  await expect(confirmation).toHaveCount(0)
  await recovery.getByRole('button', { name: 'Refresh recovery', exact: true }).click()
  await expect(recovery.getByRole('status')).toHaveText('1 recovery copies')
  expect(await earlierExists()).toBe(true)

  // A window of an earlier version that has its database open keeps it from being deleted. Nothing is reported as deleted then.
  await holdEarlier()
  await recovery.getByRole('button', { name: 'Delete recovery copies', exact: true }).click()
  await confirmation.getByRole('button', { name: 'Confirm delete recovery copies', exact: true }).click()
  await expect(recovery.getByRole('alert')).toContainText('in use by another window')
  await expect(recovery.getByRole('status')).toHaveText('1 recovery copies')
  await page.evaluate(() => (window as unknown as { heldRecovery: IDBDatabase }).heldRecovery.close())
  await confirmation.getByRole('button', { name: 'Confirm delete recovery copies', exact: true }).click()
  await expect(recovery.getByRole('status')).toHaveText('0 recovery copies')
  await expect(recovery.getByRole('alert')).toHaveCount(0)
  await expect(confirmation).toHaveCount(0)
  await expect(recovery.getByRole('checkbox')).toBeChecked()
  expect(await earlierExists()).toBe(false)
})

test('phase5 consent that cannot be stored stays off and says why', async ({ page }) => {
  await page.goto('/')
  await expect(page.getByRole('button', { name: 'Save PPTX', exact: true })).toBeEnabled()
  const recovery = await openRecovery(page)
  await expect(recovery.getByRole('status')).toHaveText('0 recovery copies')
  await page.evaluate(() => {
    const original = IDBObjectStore.prototype.put
    IDBObjectStore.prototype.put = function () {
      IDBObjectStore.prototype.put = original
      throw new DOMException('Injected test denial', 'SecurityError')
    }
  })
  await recovery.getByRole('checkbox').click()
  await expect(recovery.getByRole('alert')).toContainText('Injected test denial')
  await expect(recovery.getByRole('checkbox')).not.toBeChecked()
  await recovery.getByRole('checkbox').click()
  await expect(recovery.getByRole('checkbox')).toBeChecked()
  await expect(recovery.getByRole('alert')).toHaveCount(0)
})

test('phase5 a copy with a long filename fits in the recovery dialog', async ({ page }) => {
  await page.goto('/')
  await ready(page)
  await page.evaluate(async () => {
    const { createSessionRecoveryStore, envelope, presentation } = window.recoveryTest
    const store = createSessionRecoveryStore()
    await store.config(true)
    await store.save(envelope(await presentation('long-name', 'Long')), `${'LongName'.repeat(30)}.pptx`)
    await store.config(false)
  })
  const recovery = await openRecovery(page)
  for (const width of [1440, 390]) {
    await page.setViewportSize({ width, height: 844 })
    await expect.poll(() => recovery.evaluate(element => element.scrollWidth <= element.clientWidth)).toBe(true)
    await expect(recovery.getByRole('button', { name: /^Restore LongName/ })).toBeVisible()
    await expect(recovery.getByRole('button', { name: /^Discard LongName/ })).toBeVisible()
  }
})
