import { useLayoutEffect, useRef, useState, type RefObject } from 'react'
import { errorCode } from '../bridge/errors'
import { hubPrefsSave, hubStateRead, type HubPrefs, type HubState } from '../bridge/hub'

export type PreferenceUpdate = (prefs: HubPrefs) => HubPrefs

type Change = { update: PreferenceUpdate; settle: (accepted: boolean) => void }
type Queue = { epoch: number; session: string; base: HubState; draft: HubPrefs; waiting: Change[]; accepting: boolean }
type Options = {
  session: string
  state: HubState
  verified: boolean
  epoch: number
  rootsEpoch: RefObject<number>
  saving: RefObject<boolean>
  publish: (state: HubState, epoch: number) => void
  report: (error: unknown) => void
  refreshFailed: (error: unknown) => void
}

export function useWorkspacePreferences(options: Options) {
  const latest = useRef(options)
  const mounted = useRef(false)
  const pending = useRef<Queue | undefined>(undefined)
  const confirmed = useRef<{ epoch: number; session: string; state: HubState } | undefined>(undefined)
  const [draft, setDraft] = useState<HubPrefs>()
  const [recovering, setRecovering] = useState(false)

  useLayoutEffect(() => { latest.current = options })
  useLayoutEffect(() => {
    mounted.current = true
    return () => { mounted.current = false }
  }, [])

  const current = (queue: Queue) => mounted.current && queue.epoch === options.rootsEpoch.current &&
    queue.session === latest.current.session && queue.base.spaceId === latest.current.state.spaceId

  function confirmedBase(view: Options): HubState {
    const receipt = confirmed.current
    if (receipt?.epoch === view.epoch && receipt.session === view.session && receipt.state.spaceId === view.state.spaceId &&
        receipt.state.revision > view.state.revision) return receipt.state
    return view.state
  }

  function publishConfirmed(state: HubState, queue: Queue) {
    if (!current(queue) || state.revision < confirmedBase(latest.current).revision) return false
    confirmed.current = { epoch: queue.epoch, session: queue.session, state }
    latest.current.publish(state, queue.epoch)
    return true
  }

  async function refresh(queue: Queue, error: unknown) {
    queue.accepting = false
    setDraft(undefined)
    latest.current.report(error)
    if (errorCode(error) === 'STALE_SESSION') return
    setRecovering(true)
    try {
      const verified = await hubStateRead(queue.session, queue.base.spaceId)
      publishConfirmed(verified, queue)
    } catch (cause) {
      if (current(queue)) latest.current.refreshFailed(cause)
    } finally {
      if (mounted.current) setRecovering(false)
    }
  }

  async function drain(queue: Queue) {
    try {
      while (queue.waiting.length && current(queue)) {
        const view = latest.current
        if (!view.verified || confirmedBase(view).revision > queue.base.revision) {
          view.report({ code: 'STALE_REVISION' })
          break
        }
        const batch = queue.waiting.splice(0)
        try {
          const desired = batch.reduce((prefs, change) => change.update(prefs), queue.base.prefs)
          const guard = { spaceId: queue.base.spaceId, expectedRevision: queue.base.revision, operationId: crypto.randomUUID() }
          const saved = desired === queue.base.prefs ? queue.base : await hubPrefsSave(queue.session, desired, guard)
          if (saved.revision < queue.base.revision) throw { code: 'STALE_REVISION' }
          const accepted = publishConfirmed(saved, queue)
          if (accepted) queue.base = saved
          batch.forEach(change => change.settle(accepted))
          if (!accepted) break
        } catch (error) {
          batch.forEach(change => change.settle(false))
          if (current(queue)) await refresh(queue, error)
          break
        }
      }
    } finally {
      queue.waiting.forEach(change => change.settle(false))
      pending.current = undefined
      options.saving.current = false
      if (mounted.current) setDraft(undefined)
    }
  }

  function save(update: PreferenceUpdate): Promise<boolean> {
    const view = latest.current
    const queued = pending.current
    if (!mounted.current || !view.verified || view.epoch !== options.rootsEpoch.current ||
        (queued && (!queued.accepting || !current(queued)))) return Promise.resolve(false)
    if (!queued && options.saving.current) {
      view.report({ code: 'PREFERENCES_BUSY' })
      return Promise.resolve(false)
    }
    const base = confirmedBase(view)
    const queue = queued ?? { epoch: view.epoch, session: view.session, base, draft: base.prefs, waiting: [], accepting: true }
    queue.draft = update(queue.draft)
    setDraft(queue.draft)
    return new Promise(resolve => {
      queue.waiting.push({ update, settle: resolve })
      if (!queued) {
        pending.current = queue
        options.saving.current = true
        void drain(queue)
      }
    })
  }

  return { prefs: options.verified ? draft ?? options.state.prefs : options.state.prefs, save, recovering }
}
