import { useLayoutEffect, useMemo, useRef, useState, type DragEvent } from 'react'
import { errorCode } from '../../bridge/errors'
import {
  hubInboxEdit, hubInboxRead, hubInboxWatch, inboxPageLimit, type InboxEdit, type InboxItem, type InboxPlacement,
  type InboxRoot, type InboxSource, type InboxView,
} from '../../bridge/hubInbox'
import { hubTargetResolve, type HubProject, type HubState, type HubWriteGuard } from '../../bridge/hub'
import type { useReferenceActions } from '../useReferenceActions'
import type { ReferenceSource } from '../projectContextMenus'
import { batchLimit, problem, rootsOf, safeItem, topicsOf } from './model'

export type InboxProps = {
  session: string
  project: HubProject
  state: HubState
  busy: boolean
  readOnly: boolean
  zh: boolean
  epoch: number
  refresh: () => Promise<void>
  save: (revision: number, send: (guard: HubWriteGuard) => Promise<HubState>, reject?: (code: string) => void) => Promise<boolean>
  jump: (place: InboxPlacement) => void
  transfer?: (rows: InboxItem[]) => void
  showCanvas: () => void
  invalidate: (id: string, code: string) => void
}
type Review = { name: string; source: InboxSource }
type Candidate = ReferenceSource & { projectId?: string }
type Draft = { ids: string[]; projectId: string; topicKey: string; confirm: boolean }
const blank = (projectId: string): Draft => ({ ids: [], projectId, topicKey: '', confirm: false })

export function useInbox(props: InboxProps) {
  const { session, project, state, zh, busy, readOnly, epoch, save, invalidate } = props
  const { revision, spaceId } = state
  const [open, setOpen] = useState(false)
  const [attempt, retry] = useState(0)
  const [loaded, setLoaded] = useState<InboxView>()
  const [page, setPage] = useState({ revision, epoch, offset: 0 })
  const offset = page.revision === revision && page.epoch === epoch ? page.offset : 0
  const [knownWatches, setKnownWatches] = useState<InboxRoot[]>([])
  const [error, setError] = useState('')
  const [message, setMessage] = useState('')
  const [tab, setTab] = useState<InboxItem['state']>('pending')
  const [draft, update] = useState(() => blank(project.id))
  const [review, setReview] = useState<Review[]>([])
  const [resolving, setResolving] = useState(false)
  const [captureOpen, setCaptureOpen] = useState(false)
  const [manual, setManual] = useState(false)
  const drag = useRef<string[]>([])
  const ticket = useRef(0)
  const roots = useMemo(() => rootsOf(state.projects.map(p => p.id === project.id ? project : p)), [state.projects, project])
  const ready = loaded?.revision === revision && loaded.spaceId === spaceId
  const view = ready ? loaded : undefined
  const items = useMemo(() => view?.items.map(row => safeItem(row, roots)) ?? [], [view, roots])
  const watching = view?.watching ?? knownWatches
  const waiting = !ready && !error
  const disabled = busy || readOnly || resolving
  const clearReview = () => {
    ticket.current++
    setReview([])
    setResolving(false)
  }
  const show = () => { props.showCanvas(); setOpen(true) }
  const close = () => { setOpen(false); clearReview(); update(blank(project.id)) }
  useLayoutEffect(() => {
    drag.current = []
    setKnownWatches([])
    setLoaded(undefined)
    setError('')
    clearReview()
    update(blank(project.id))
    return () => { ticket.current++ }
  }, [session, project.id, spaceId, revision, epoch, attempt])
  useLayoutEffect(() => {
    let live = true
    if (open) {
      setLoaded(undefined)
      setError('')
      void hubInboxRead(session, { spaceId, expectedRevision: revision, ...(offset ? { offset } : {}) })
        .then(result => {
          if (!live) return
          setKnownWatches(result.watching)
          setLoaded(result)
        })
        .catch(err => { if (live) setError(String(errorCode(err))) })
    }
    return () => { live = false }
  }, [session, project.id, spaceId, revision, epoch, open, attempt, offset])
  useLayoutEffect(() => {
    if (review.some(row => !roots.some(r => r.available && r.folderId === row.source.folderId &&
      r.projectId === row.source.projectId))) clearReview()
  }, [review, roots])

  const changePage = (direction: -1 | 1) => {
    if (busy || resolving || (direction === 1 && !view)) return
    const next = direction < 0 ? Math.max(0, offset - inboxPageLimit) : offset + view!.items.length
    if (direction > 0 && next >= view!.total) return
    drag.current = []
    update(blank(project.id))
    setMessage('')
    setPage({ epoch, revision, offset: next })
  }
  const reject = (code: string, folderIds: string[]) => {
    setMessage(problem(code, zh))
    if (!['STALE_SESSION', 'STALE_REVISION', 'VOLUME_OFFLINE', 'UNBOUND', 'ACCESS_DENIED', 'IDENTITY_CHANGED'].includes(code)) return
    clearReview()
    retry(i => i + 1)
    for (const id of new Set(folderIds)) {
      if (project.folders.some(f => f.id === id)) invalidate(id, code)
    }
  }

  async function verify(sources: Candidate[], prepared?: ReturnType<ReturnType<typeof useReferenceActions>['pendingSources']>) {
    if (disabled) return
    show()
    clearReview()
    setMessage('')
    if (!sources.length || sources.length > batchLimit || sources.some(s => !s.relPath.length)) {
      setMessage(problem(sources.length > batchLimit ? 'TOO_MANY' : 'EXTERNAL', zh))
      return
    }
    const request = ++ticket.current
    setResolving(true)
    const pinned = prepared ? await prepared.result : undefined
    if (request !== ticket.current) return
    if (prepared !== undefined && (!pinned || !prepared?.valid() || pinned.length !== sources.length)) {
      setResolving(false)
      setMessage(problem('IDENTITY_CHANGED', zh))
      return
    }
    const rows: Review[] = []
    for (const { folderId, projectId = project.id, kind, relPath } of sources) {
      const root = roots.find(r => r.projectId === projectId && r.folderId === folderId)
      try {
        if (!root?.available) throw { code: 'ACCESS_DENIED' }
        const target = pinned?.[rows.length] ?? await hubTargetResolve(session, {
          spaceId, projectId, folderId, kind, expectedRevision: revision, selector: { by: 'entry', relPath },
        })
        if (request !== ticket.current) return
        if (target.spaceId !== spaceId || target.projectId !== projectId || target.folderId !== folderId ||
            target.kind !== kind || !target.catalogRevision) throw { code: 'IDENTITY_CHANGED' }
        const { stableId, catalogRevision } = target
        rows.push({ source: { spaceId, projectId, folderId, stableId, kind, catalogRevision },
          name: [root.name, ...relPath].join(' / ') })
      } catch (err) {
        if (request !== ticket.current) return
        setResolving(false)
        reject(String(errorCode(err)), [folderId])
        return
      }
    }
    setManual(false)
    setReview(rows)
    setResolving(false)
  }
  const selected = items.filter(i => draft.ids.includes(i.id) && i.state === tab)
  const destination = state.projects.find(p => p.id === draft.projectId)
  const topics = topicsOf(destination)
  const eligible = (projectId: string) => selected.every(item => !item.unavailable && item.eligibleProjectIds.includes(projectId))
  const canPlace = !!selected.length && selected.length === draft.ids.length && tab === 'pending' &&
    eligible(draft.projectId) && topics.some(t => t.key === draft.topicKey)
  const edit = async (input: InboxEdit) => {
    if (disabled) return false
    setMessage('')
    const ids = input.op === 'source' ? input.selections.map(s => s.folderId) :
      input.op === 'reference' ? selected.flatMap(item => item.sourceFolderId ?? []) : []
    const ok = await save(revision, guard => hubInboxEdit(session, input, guard), code => reject(code, ids))
    if (!ok) return false
    if (input.op === 'source' || input.op === 'capture') {
      setTab('pending')
      setMessage(zh ? '已加入收集箱' : 'Added to inbox')
    } else if (input.op === 'reference') {
      setTab('classified')
      setMessage(zh ? '已归类，可定位到画布' : 'Filed. Locate on the canvas.')
    } else setMessage(input.op === 'ignore' ? (zh ? '已忽略' : 'Ignored') : (zh ? '已恢复' : 'Restored'))
    return true
  }
  const place = () => {
    if (!canPlace || !draft.confirm) return
    const cards = destination!.canvasMeta!.freeCards
    const topic = cards.find(card => 'card:' + card.id === draft.topicKey)
    const x = Math.round(topic?.x ?? 320)
    let y = Math.round((topic?.y ?? 80) + 140)
    while (cards.some(c => Math.abs(c.y - y) < 160 && c.x > x - 240 && c.x < x + Math.min(4, selected.length) * 260)) y += 160
    void edit({ op: 'reference', projectId: draft.projectId, topicKey: draft.topicKey,
      items: selected.map(i => i.catalogRevision ? { id: i.id, catalogRevision: i.catalogRevision } : { id: i.id }), x, y })
  }
  const watch = async (root: InboxRoot, enabled: boolean) => {
    if (disabled || (enabled ? !view : !watching.some(w => w.folderId === root.folderId && w.projectId === root.projectId))) return
    setMessage('')
    const ok = await save(revision, guard => hubInboxWatch(session, root, enabled, guard), code => reject(code, [root.folderId]))
    if (ok) setMessage(enabled ? (zh ? '已开始监听' : 'Watching folder') : (zh ? '已停止监听' : 'Stopped watching'))
  }
  function begin(e: DragEvent, row: InboxItem) {
    if (disabled || row.state !== 'pending' || row.unavailable) { e.preventDefault(); return }
    drag.current = draft.ids.includes(row.id) ? draft.ids : [row.id]
    e.dataTransfer.effectAllowed = props.transfer && row.format === 'file' ? 'all' : 'link'
    e.dataTransfer.setData('application/x-folderweave-inbox', '1')
  }
  function target(key: string, hover: (key: string | null) => void, fallback: {
    onDragOver: (e: DragEvent) => void; onDrop: (e: DragEvent) => void; onDragLeave: () => void
  }) {
    return { ...fallback,
      onDragOver(e: DragEvent) {
        if (!drag.current.length) return fallback.onDragOver(e)
        e.preventDefault()
        e.stopPropagation()
        e.dataTransfer.dropEffect = 'link'
        hover(key)
      },
      onDrop(e: DragEvent) {
        if (!drag.current.length) return fallback.onDrop(e)
        e.preventDefault()
        e.stopPropagation()
        hover(null)
        const ids = drag.current
        drag.current = []
        if (disabled || ids.some(id => !items.find(i => i.id === id)?.eligibleProjectIds.includes(project.id))) {
          setMessage(problem('NO_ACCESS', zh))
          return
        }
        setMessage('')
        const targetKey = key.startsWith('topic:') && project.canvasMeta?.freeCards.some(c =>
          c.kind === 'topic' && 'topic:' + c.id === key) ? 'card:' + key.slice(6) : key
        update({ ids, projectId: project.id, topicKey: targetKey, confirm: true })
      },
    }
  }
  return {
    dragged: () => {
      const dragged = items.filter(i => drag.current.includes(i.id))
      return dragged.length === drag.current.length ? dragged : []
    },
    ...props, roots, view, watching, offset, changePage, items, selected, draft, update, eligible, canPlace, topics, open, show, close,
    message, setMessage, review, clearReview, resolving, disabled, verify, edit, place, watch,
    captureOpen, setCaptureOpen, manual, setManual, tab, waiting, error, begin, target, end: () => { drag.current = [] },
    refreshView: async () => { await props.refresh(); setPage({ revision, epoch, offset: 0 }); retry(i => i + 1) },
    switchTab: (next: InboxItem['state']) => { setTab(next); update(blank(project.id)); setMessage('') },
  }
}
export type Inbox = ReturnType<typeof useInbox>
