import { inspectRules, loadRenameForm, renameDraft, type RenameForm } from './batchRenameModel'
import { sameContinuation, type ResumeVersionDraft } from './versions/ResumeVersion'
import { checkSource, originalForm, validOriginal, previewOriginal, type OriginalForm, type Binding } from './originalTransfer'
import type { TransferConsent, OriginalOperation } from '../bridge/hubTransfer'
import { useLayoutEffect, useMemo, useRef, useState, type DragEvent } from 'react'
import { errorCode } from '../bridge/errors'
import { transferRoots } from './transferRoots'
import { hubProjectFolderReveal, hubTargetResolve, type HubState } from '../bridge/hub'
import type { InboxItem } from '../bridge/hubInbox'
import { hubTransferHistory, hubTransferPreview, validContinuationRename, validCreation, type Creation, type CreateKind, type FileOperation, type TransferHistory, type TransferPlace,
  type TransferPreview, type TransferRoute } from '../bridge/hubTransfer'
import type { useReferenceActions } from './useReferenceActions'

type Prepared = ReturnType<ReturnType<typeof useReferenceActions>['pendingSources']>
type Source = TransferRoute & { inboxId?: string; catalogRevision?: string }
type Request = { sources: Source[]; destination?: TransferRoute; hint?: FileOperation; prepared?: Prepared }
type Page = RenameForm | { type:'batchLoading' } | ResumeVersionDraft | OriginalForm | { type: 'request'; request: Request } | { type: 'history' } | { type: 'error' }
  | { type: 'create'; draft: Creation; destination?: TransferRoute; catalogRevision?: string }
type Props = {
  session: string; state: HubState; projectId: string; enabled: boolean; zh: boolean; epoch: number
  apply: (id: string, revision: number, consent?: TransferConsent) => Promise<void>; toast: (message: string) => void
  allowed: (folderId: string) => boolean; done: (preview: TransferPreview) => void
}
export function inboxSources(rows: InboxItem[]) {
  if (!rows.length || rows.length > 100 || rows.some(r => r.format !== 'file' || r.state !== 'pending' ||
    r.unavailable || !r.sourceFolderId || !r.sourceProjectId || !r.catalogRevision || !r.relPath?.length)) return []
  return rows.map(r => ({ inboxId: r.id, projectId: r.sourceProjectId!, folderId: r.sourceFolderId!,
    relPath: r.relPath!, catalogRevision: r.catalogRevision! }))
}
export function dragChoice(e: DragEvent): FileOperation | undefined {
  if (e.altKey || e.ctrlKey) return 'copy'
  if (e.shiftKey || e.metaKey) return 'move'
}
export const historyAction = (r: TransferHistory) => r.status === 'pending' ? 'resume' : r.status === 'completed' ? 'undo' : 'redo'

export function useCanvasTransfer({ session, state, projectId, enabled, epoch, apply, zh, toast, allowed, done }: Props) {
  const { spaceId, revision } = state
  const [page, setPage] = useState<Page>()
  const [plan, setPlan] = useState<TransferPreview>()
  const [rows, setRows] = useState<TransferHistory[]>([])
  const [error, setError] = useState('')
  const [reading, setReading] = useState(false)
  const [applying, setApplying] = useState(false)
  const [located, setLocated] = useState<string[]>([])
  const [initialize, setInitialize] = useState(false)
  const [ack, setAck] = useState(false)
  const [rebound, setRebound] = useState(false)
  const [pointer, point] = useState<{ label: string; x: number; y: number }>()
  const liveScope = useRef<symbol | undefined>(undefined)
  const ticket = useRef(0)
  const writing = useRef(false)
  const readScope = { spaceId, expectedRevision: revision }
  const routeAllowed = (r: TransferRoute) => (r.projectId !== projectId || allowed(r.folderId)) &&
    state.projects.some(p => p.id === r.projectId && p.folders.some(f => f.id === r.folderId && f.status === 'available'))
  const ready = (value: TransferPreview) => value.items.every(i => (!i.source || routeAllowed(i.source)) && routeAllowed(i.destination))
  const reset = () => {
    setPlan(undefined)
    setInitialize(false)
    setAck(false)
    setLocated([])
    setRebound(false)
    setError('')
    setReading(false)
    point(undefined)
    return ++ticket.current
  }
  const clear = () => {
    reset()
    setRows([])
    setPage(undefined)
  }
  // 仅保留手填名称和格式。修订变化或目录失效后绝不沿用旧路径及确认凭据。
  const revoke = () => {
    reset()
    setRows([])
    setPage(current => {
      if (writing.current) return
      if (current?.type === 'resumeVersion' && current.name) return { type: 'resumeVersion', name: current.name }
      if (current?.type === 'create' && current.draft.name) return { type: 'create', draft: current.draft }
      if (current?.type === 'original' && (current.name || current.path)) return {
        ...current, route: undefined, batch: undefined, catalogRevision: undefined, resumeTarget: undefined,
      }
    })
  }
  useLayoutEffect(() => {
    liveScope.current = Symbol()
    const endDrag = () => point(undefined)
    window.addEventListener('dragend', endDrag)
    window.addEventListener('drop', endDrag)
    window.addEventListener('folderweave-hub-roots-changed', revoke)
    return () => {
      liveScope.current = undefined
      ticket.current++
      window.removeEventListener('dragend', endDrag)
      window.removeEventListener('drop', endDrag)
      window.removeEventListener('folderweave-hub-roots-changed', revoke)
    }
  }, [session, spaceId, projectId])
  useLayoutEffect(clear, [session, spaceId, projectId, enabled])
  useLayoutEffect(() => {
    // 中断回执和授权刷新完成的顺序不固定。刷新后只重读不含路径的批次记录。
    if (page?.type === 'history' && error === 'TRANSFER_PENDING' && enabled) void history(undefined, error)
    else revoke()
  }, [revision, epoch])
  const roots = useMemo(() => transferRoots(state), [state.projects])
  const request = page?.type === 'request' ? page.request : undefined
  const original = page?.type === 'original' ? page : undefined
  const renameForm = page?.type === 'batchRename' ? page : undefined
  const creation = page?.type === 'create' ? page : undefined
  const versionDraft = page?.type === 'resumeVersion' ? page : undefined
  const versionTarget = versionDraft?.batch?.continuationDestination
  const routes = plan?.items.flatMap(i => i.source ? [i.source, i.destination] : [i.destination]) ??
    (renameForm ? [renameForm.route] : versionTarget ? [versionTarget] : original?.route ? [original.route] : creation?.destination ? [creation.destination] : request ? [...request.sources, ...(request.destination ? [request.destination] : [])] : [])
  const destinations = [...new Map(routes.map(r => [r.folderId, r])).values()]
  const needsCheck = destinations.some(r => roots.ambiguous(r) && !located.includes(r.folderId))
  const valid = (!renameForm || routeAllowed(renameForm.route)) && (!versionTarget || routeAllowed(versionTarget)) && (!versionDraft?.prior || ready(versionDraft.prior)) &&
    (!original?.route || routeAllowed(original.route)) && (!creation?.destination || routeAllowed(creation.destination)) && (!plan || ready(plan)) && (!request || (request.sources.every(routeAllowed) &&
    (!request.destination || routeAllowed(request.destination)) && (!request.prepared || request.prepared.valid())))
  useLayoutEffect(() => { if (!valid) revoke() }, [valid])

  const fail = (err: unknown) => {
    const code = String(errorCode(err))
    reset()
    setPage(current => {
      if (current?.type === 'batchRename' && ['INVALID_NAME','INVALID_INPUT','TARGET_EXISTS','INVALID_REGEX','RULE_LIMIT'].includes(code)) {
        return { ...current, checking:false, evidence:undefined }
      }
      if (current?.type === 'resumeVersion') return { type: 'resumeVersion', name: current.name }
      if (current?.type === 'original') {
        if (code === 'RESTORE_PARENT_UNAVAILABLE' && current.action === 'restore') {
          return { ...current, parentUnavailable: true }
        }
        if (code === 'INVALID_INPUT' || code === 'INVALID_NAME' ||
            (code === 'NOT_FOUND' && current.action === 'restore' && current.location === 'other')) return current
        return {...current, route:undefined, batch:undefined, catalogRevision:undefined, resumeTarget:undefined}
      }
      if (current?.type !== 'create') return { type: 'error' }
      if (code === 'INVALID_INPUT' && current.catalogRevision) return current
      return { type: 'create', draft: current.draft }
    })
    setError(code)
  }
  async function locate(root: TransferRoute) {
    if (!valid || !enabled || writing.current || reading || !routeAllowed(root)) return
    const token = ++ticket.current
    setReading(true)
    try {
      await hubProjectFolderReveal(session, root.projectId, root.folderId, [], 'reveal')
      if (token === ticket.current) setLocated(old => old.includes(root.folderId) ? old : [...old, root.folderId])
    } catch (err) {
      if (token === ticket.current) fail(err)
    } finally {
      if (token === ticket.current) setReading(false)
    }
  }
  function start(next: Request) {
    if (!enabled || writing.current || !next.sources.length || next.sources.length > 100 ||
        !next.sources.every(routeAllowed) || (next.destination && !routeAllowed(next.destination))) return
    reset()
    setPage({ type: 'request', request: next })
  }
  async function create(folderId: string, relPath: string[], kind: CreateKind = 'folder') {
    const destination = { projectId, folderId, relPath }
    if (!enabled || writing.current || !routeAllowed(destination)) return
    const token = reset()
    setPage({ type: 'create', destination, draft: { kind, name: '' } })
    setReading(true)
    try {
      // 打开表单时锁定本次选择的目录快照，输入期间若替换目录，预演将拒绝。
      const proof = await hubTargetResolve(session, { ...readScope, projectId, folderId, kind: 'folder',
        selector: { by: 'entry', relPath } })
      if (ticket.current === token) setPage(current => current?.type === 'create'
        ? { ...current, catalogRevision: proof.catalogRevision } : current)
    } catch (err) {
      if (ticket.current === token) fail(err)
    } finally {
      if (ticket.current === token) setReading(false)
    }
  }
  function editCreation(draft: Creation) {
    if (!creation?.destination || writing.current || !enabled) return
    if (creation.catalogRevision) reset()
    setPage({ ...creation, draft })
  }
  async function previewCreation() {
    if (!enabled || !valid || !creation?.destination || !creation.catalogRevision || !validCreation(creation.draft) ||
        reading || writing.current) return
    const token = reset()
    setReading(true)
    try {
      const result = await hubTransferPreview(session, { ...readScope, action: 'create', create: creation.draft,
        destination: { ...creation.destination, catalogRevision: creation.catalogRevision } })
      if (ticket.current === token) setPlan(result)
    } catch (err) {
      if (ticket.current === token) fail(err)
    } finally {
      if (ticket.current === token) setReading(false)
    }
  }
  async function preview(action: FileOperation) {
    if (!request?.destination || !valid || !enabled || writing.current || reading) return
    const token = reset()
    setReading(true)
    const resolve = async (route: Source, kind: 'file' | 'folder') => {
      const { projectId, folderId, relPath } = route
      const proof = await hubTargetResolve(session, { ...readScope, projectId, folderId, kind, selector: { by: 'entry', relPath } })
      if (route.catalogRevision && route.catalogRevision !== proof.catalogRevision) throw { code: 'RESCAN_REQUIRED' }
      return proof.catalogRevision
    }
    try {
      const { sources, destination, prepared } = request
      const pinned = await prepared?.result
      if (prepared && (!prepared.valid() || pinned?.length !== sources.length)) throw { code: 'RESCAN_REQUIRED' }
      const places: TransferPlace[] = []
      // 不并发扫描同一授权根，沿用拖起时的源凭据，禁止同名替换件接手。
      for (const source of sources) {
        if (token !== ticket.current) return
        const target = pinned?.[places.length]
        if (prepared && (!target?.catalogRevision || target.spaceId !== spaceId || target.projectId !== source.projectId ||
            target.folderId !== source.folderId || target.kind !== 'file')) throw { code: 'RESCAN_REQUIRED' }
        places.push({ ...source, catalogRevision: target?.catalogRevision ?? await resolve(source, 'file') })
      }
      if (token !== ticket.current) return
      const catalogRevision = await resolve(destination, 'folder')
      if (token !== ticket.current) return
      const result = await hubTransferPreview(session, { ...readScope, action, sources: places,
        destination: { ...destination, catalogRevision } })
      if (token === ticket.current) setPlan(result)
    } catch (err) {
      if (token === ticket.current) fail(err)
    } finally {
      if (token === ticket.current) setReading(false)
    }
  }
  async function startBatchRename(folderId:string, relPath:string[], selection:string[], binding:Parameters<typeof loadRenameForm>[4]) {
    if (!enabled || writing.current || !routeAllowed({projectId, folderId, relPath})) return
    const token = reset()
    setReading(true)
    setPage({ type:'batchLoading' })
    try {
      const project = state.projects.find(p => p.id === projectId)!
      const form = await loadRenameForm(session, { ...readScope, projectId, folderId, relPath }, project.name,
        selection, binding, () => token === ticket.current)
      if (token === ticket.current) setPage(form)
    } catch (err) {
      if (token === ticket.current) fail(err)
    } finally {
      if (token === ticket.current) setReading(false)
    }
  }
  function editBatch(change: Partial<Pick<RenameForm,'rule'|'custom'|'selected'|'page'>>) {
    if (!renameForm || !enabled || !valid || reading || writing.current) return
    reset()
    setPage({ ...renameForm, ...change, checking:false,
      evidence:change.rule || change.selected ? undefined : renameForm.evidence })
  }
  async function checkBatchRules() {
    if (!renameForm || !enabled || !valid || reading || writing.current || renameForm.checking) return
    const token = reset()
    setPage({ ...renameForm, checking:true, evidence:undefined })
    try {
      const evidence = await inspectRules(session, readScope, renameForm)
      if (token === ticket.current) setPage({ ...renameForm, checking:false, evidence })
    } catch (err) {
      if (token === ticket.current) fail(err)
    }
  }
  async function previewBatch() {
    if (!renameForm || !enabled || !valid || reading || writing.current) return
    const { ready: validNames, sources, newNames, ruleProofs } = renameDraft(renameForm)
    if (!validNames) return
    const token = reset()
    setReading(true)
    try {
      const result = await hubTransferPreview(session, { ...readScope, action:'batchRename', sources, newNames, ...(ruleProofs && { ruleProofs }) })
      if (token !== ticket.current) return
      if (!ready(result)) throw { code:'ACCESS_DENIED' }
      setPlan(result)
    } catch (err) {
      if (token === ticket.current) fail(err)
    } finally {
      if (token === ticket.current) setReading(false)
    }
  }
  async function startOriginal(action: OriginalOperation, folderId: string, relPath: string[], binding: Binding) {
    const route = { projectId, folderId, relPath }
    if (!enabled || writing.current || !routeAllowed(route) || !relPath.length) return
    const token = reset()
    const form = originalForm(action, route)
    setPage(form)
    setReading(true)
    try {
      const catalogRevision = await checkSource(session, readScope, route, binding, () => ticket.current === token)
      if (token === ticket.current) setPage({ ...form, catalogRevision })
    } catch (err) {
      if (token === ticket.current) fail(err)
    } finally {
      if (token === ticket.current) setReading(false)
    }
  }
  function editOriginal(change: Partial<Pick<OriginalForm,'name'|'days'|'location'|'path'>>) {
    if (!original?.route || writing.current || reading || !enabled) return
    reset()
    setPage({ ...original, ...change })
  }
  async function inspectOriginal(form = original) {
    if (!form?.route || !enabled || writing.current || !routeAllowed(form.route) || !validOriginal(form)) return
    const token = reset()
    setReading(true)
    try {
      const result = await previewOriginal(session, readScope, form, () => ticket.current === token)
      if (token !== ticket.current || !result) return
      if (!ready(result)) throw { code:'ACCESS_DENIED' }
      if (result.action === 'resume') {
        const item = result.items[0]!
        if (item.completed || (!form.resumeTarget && !form.parentUnavailable && item.conflict !== 'TARGET_EXISTS')) {
          setPage({type:'history'})
        } else if (!form.resumeTarget && !form.parentUnavailable) {
          setPage({...form, resumeTarget:item.destination})
        }
      }
      setPlan(result)
    } catch (err) {
      if (token === ticket.current) fail(err)
    } finally {
      if (token === ticket.current) setReading(false)
    }
  }
  function editVersionName(name: string) {
    if (!versionTarget || !versionDraft || !enabled || !valid || reading || writing.current) return
    reset()
    setPage({ ...versionDraft, name })
  }
  async function renameVersion() {
    const batch = versionDraft?.batch
    if (!batch || !versionDraft || !enabled || !valid || reading || writing.current ||
        !validContinuationRename(batch, versionDraft.name)) return
    await review(batch, versionDraft)
  }
  async function review(batch: TransferHistory, redirect?: ResumeVersionDraft) {
    if (!enabled || writing.current || (batch.continuation && batch.status !== 'pending')) return
    if (batch.action === 'trash' && (batch.status === 'completed' || (batch.status === 'pending' && batch.reverse))) {
      if (!batch.trash || !routeAllowed(batch.trash.original)) return fail({code:'ACCESS_DENIED'})
      const form = originalForm('restore', batch.trash.original, batch)
      setPage(form)
      return inspectOriginal(form)
    }
    const target = batch.continuationDestination
    if (target && !routeAllowed(target)) return fail({ code: 'ACCESS_DENIED' })
    const token = reset()
    setReading(true)
    try {
      const result = await hubTransferPreview(session, { ...readScope, batchId: batch.batchId, action: historyAction(batch),
        ...(redirect && { newName: redirect.name }) }, batch)
      if (token !== ticket.current) return
      if (!ready(result)) throw { code: 'ACCESS_DENIED' }
      if (redirect?.prior && !sameContinuation(redirect.prior, result)) throw { code: 'INVALID_PREVIEW' }
      const item = result.items[0]!
      if (target && !item.completed && (item.conflict === 'TARGET_EXISTS' || (redirect && !item.conflict))) {
        setPage({ type:'resumeVersion', batch, name:redirect?.name ?? '', prior:redirect?.prior ?? result })
      } else if (redirect && item.conflict) throw { code:item.conflict }
      setPlan(result)
    } catch (err) {
      if (token !== ticket.current) return
      if (target && errorCode(err) === 'VERSION_NAME_CONFLICT' && routeAllowed(target)) {
        setPage(redirect ?? { type:'resumeVersion', batch, name:'' })
        setError('VERSION_NAME_CONFLICT')
      } else fail(err)
    } finally {
      if (token === ticket.current) setReading(false)
    }
  }
  async function history(shortcut?: 'undo' | 'redo', message = '') {
    if (!enabled || writing.current) return
    const token = reset()
    setRows([])
    setReading(true)
    setPage({ type: 'history' })
    setError(message)
    try {
      const batches = await hubTransferHistory(session, spaceId)
      if (token !== ticket.current) return
      setRows(batches)
      const target = shortcut && batches.find(b => !b.continuation && historyAction(b) === shortcut)
      if (target) await review(target)
    } catch (err) {
      if (token === ticket.current) fail(err)
    } finally {
      if (token === ticket.current) setReading(false)
    }
  }
  const requireAck = plan?.operation !== 'trash'
  const consentReady = (!requireAck || ack) && (!plan?.initializePrivateProject || initialize)
  async function confirm() {
    if (!enabled || !valid || needsCheck || !plan?.canApply || !consentReady || (plan.rebindings.length && !rebound) || reading || writing.current) return
    writing.current = true
    setApplying(true)
    const current = ticket.current
    const origin = liveScope.current
    try {
      await apply(plan.previewId, revision, {
        ...(plan.requiresApfsAck && ack ? { apfsAcknowledged: true } : {}),
        ...(plan.initializePrivateProject && initialize ? { initializePrivateProject: true } : {}),
      })
      if (origin && liveScope.current === origin) {
        clear()
        done(plan)
        toast(zh ? '文件操作完成，可在文件操作记录中查看' : 'Done. See file history for details.')
      }
    } catch (err) {
      if (!origin || liveScope.current !== origin) return
      writing.current = false
      if (errorCode(err) === 'TRANSFER_PENDING') void history(undefined, 'TRANSFER_PENDING')
      else if (current === ticket.current) fail(err)
    } finally {
      writing.current = false
      if (liveScope.current) setApplying(false)
    }
  }
  const hint = (e: DragEvent, label: string) => {
    point({ label, x: Math.max(8, Math.min(e.clientX + 16, window.innerWidth - 272)),
      y: Math.max(8, Math.min(e.clientY + 12, window.innerHeight - 64)) })
  }
  return { startBatchRename, renameForm, checkBatchRules, editBatch, previewBatch, editVersionName, renameVersion, original, editOriginal, inspectOriginal, startOriginal, requireAck, initialize, setInitialize, consentReady, routeAllowed,
    state, zh, page, plan, request, creation, create, editCreation, previewCreation, roots, destinations, needsCheck, locate, located, error, rows, ack, setAck, rebound, setRebound, applying, reading, start, review, preview, history,
    confirm, pointer, hint, leave: () => point(undefined), close: () => { if (!writing.current) clear() } }
}
export type Transfer = ReturnType<typeof useCanvasTransfer>
