import { usePreviewChanges } from './usePreviewChanges'
import { useLayoutEffect, useRef, useState, type RefObject } from 'react'
import { GripVertical, X } from 'lucide-react'
import { errorCode } from '../bridge/errors'
import { hubTargetResolve, type HubDirEntry, type HubResolvedTarget } from '../bridge/hub'
import { hubExternalAction, hubExternalCopyText, type CopyTextAction, type ExternalAction } from '../bridge/hubExternal'
import type { ReferenceSource } from './projectContextMenus'
import { useCanvasEditorFocus } from './useCanvasEditorFocus'

type Scope = {
  session: string; spaceId: string; projectId: string; revision: number; zh: boolean
  access: RefObject<Map<string, symbol>>
  // undefined 表示尚未预览，可以首次按条目核实。null 表示已预览但目前不可外发。
  fileBinding: (source: ReferenceSource) => HubResolvedTarget | Promise<HubResolvedTarget | null> | null | undefined
  invalidate: (folderId: string, code: string) => void
  preview: (folderId: string, entry: ExternalEntry) => void
  expire: (target: Pick<HubResolvedTarget, 'folderId' | 'relPath'>) => void
  refresh: (previous: Pick<HubResolvedTarget, 'folderId' | 'relPath'>, current: HubResolvedTarget) => void
}
type Ticket = { proof: HubResolvedTarget; authorized: () => boolean; current: () => boolean; entry?: HubDirEntry }
type RequestAction = Exclude<ExternalAction, 'recheck'>
export type ExternalEntry = HubDirEntry & { proof?: HubResolvedTarget; expectedCatalogRevision?: string }
const revoked = new Set(['IDENTITY_CHANGED','NOT_FOUND','UNBOUND','STALE_SESSION','STALE_REVISION','VOLUME_OFFLINE','ACCESS_DENIED','AMBIGUOUS','RESCAN_REQUIRED'])
const messages: Record<string, [string, string]> = {
  UNVERIFIED: ['未能核实原件身份，仅可预览。', 'File identity unverified. Preview only.'],
  APP_UNAVAILABLE: ['没有可用的关联应用，请选择其他应用打开。', 'No associated app is available. Choose another app.'],
  EXTERNAL_CANCELLED: ['已取消', 'Cancelled'],
  UNSUPPORTED_PLATFORM: ['此平台暂不支持该操作。', 'Not supported on this platform.'],
  TOO_MANY_ITEMS: ['一次最多复制 100 项。', 'Copy up to 100 items at a time.'],
  OPERATION_CONFLICT: ['此操作已处理，请核对结果。', 'Already processed. Check the result.'],
  ACCESS_DENIED: ['访问权限已失效，请重新核实授权。', 'Access expired. Check permissions.'],
  EXTERNAL_FORMAT_BLOCKED: ['此格式不允许外部打开。', 'This file format cannot be opened externally.'],
  VOLUME_OFFLINE: ['原件所在磁盘已离线。', 'The original volume is offline.'],
  NOT_FOUND: ['原件已失联，请刷新目录。', 'Original not found. Refresh the folder.'],
  AMBIGUOUS: ['原件身份有歧义，请重新核实。', 'The original is ambiguous. Verify it again.'],
  STALE_SESSION: ['工作空间已切换，请重新核实。', 'Workspace changed. Verify again.'],
  STALE_REVISION: ['工作台已变化，请刷新后重新核实。', 'Workspace changed. Refresh and verify again.'],
  RESCAN_REQUIRED: ['目录已变化，请刷新后重新核实。', 'Folder changed. Refresh and verify again.'],
  IDENTITY_CHANGED: ['原件身份已变化，请刷新目录。', 'Original changed. Refresh the folder.'],
  UNBOUND: ['请重新授权原目录。', 'Authorize the original folder again.'],
  EXTERNAL_FAILED: ['系统操作未能确认，请检查结果。', 'Could not confirm the system action. Check the result.'],
}

export function useExternalActions(scope: Scope) {
  const { session, spaceId, projectId, revision, zh, access } = scope
  const previews = usePreviewChanges(scope)
  const latest = useRef(scope)
  const generation = useRef(0)
  const pending = useRef(new Map<string, Ticket>())
  const returns = useRef(0)
  const focused = useRef(document.hasFocus())
  const [choice, setChoice] = useState<Ticket>()
  const [notice, setNotice] = useState<{ text: string; error?: boolean }>()
  const { panel, remember } = useCanvasEditorFocus(!!choice)
  useLayoutEffect(() => { latest.current = scope })
  const fail = (folderId: string, err: unknown, checking = false) => {
    const code = String(errorCode(err) ?? '')
    if ((checking && code !== 'EXTERNAL_FORMAT_BLOCKED') || revoked.has(code)) latest.current.invalidate(folderId, code)
    const message = messages[code] ?? messages.EXTERNAL_FAILED!
    setNotice({ text: message[zh ? 0 : 1], error: code !== 'EXTERNAL_CANCELLED' })
  }
  const recheck = async ({ proof, authorized }: Ticket) => {
    if (!authorized()) return
    // 外部编辑器接手后，普通工作台写入可以推进修订。返回时由宿主按原 ID 重查。
    const revision = latest.current.revision
    const current = () => authorized() && latest.current.revision === revision
    latest.current.expire(proof)
    try {
      const updated = await hubExternalAction(session, { ...proof, revision }, 'recheck')
      if (current()) latest.current.refresh(proof, updated)
    } catch (err) {
      if (current()) fail(proof.folderId, err, true)
    }
  }
  useLayoutEffect(() => {
    const reset = () => {
      ++generation.current
      pending.current.clear()
      setChoice(undefined)
      setNotice(undefined)
    }
    reset()
    // 应用选择面板关闭也会让工作台短暂回焦。外部编辑器接手后，窗口仍可见但已失焦。
    const left = () => { focused.current = false }
    const returned = (event: Event) => {
      if (event.type === 'focus') focused.current = true
      if (document.hidden || !focused.current) return
      ++returns.current
      // 在请求前取走票据，避免 focus 和 visibilitychange 重复触发。
      const opened = Array.from(pending.current.values())
      pending.current.clear()
      for (const ticket of opened) void recheck(ticket)
    }
    window.addEventListener('folderweave-hub-roots-changed', reset)
    window.addEventListener('blur', left)
    window.addEventListener('focus', returned)
    document.addEventListener('visibilitychange', returned)
    return () => {
      ++generation.current
      pending.current.clear()
      window.removeEventListener('folderweave-hub-roots-changed', reset)
      window.removeEventListener('blur', left)
      window.removeEventListener('focus', returned)
      document.removeEventListener('visibilitychange', returned)
    }
  }, [session, spaceId, projectId])
  useLayoutEffect(() => {
    if (choice && !choice.current()) setChoice(undefined)
  })

  const builtin = ({ proof, entry, current }: Ticket) => {
    if (current() && entry) latest.current.preview(proof.folderId, { ...entry, proof })
  }
  const deliver = async (ticket: Ticket, action: RequestAction) => {
    const { proof, current } = ticket
    if (!current()) return
    try {
      const before = returns.current
      await hubExternalAction(session, proof, action)
      if (!ticket.authorized()) return
      if (action === 'open' || action === 'openPreferred' || action === 'openWith') {
        // 切回工作台可能比启动回执更早到达。仅补一次只读核验，绝不重发打开。
        if (before !== returns.current && focused.current && !document.hidden) void recheck(ticket)
        else pending.current.set(proof.folderId + ':' + proof.stableId, ticket)
      } else if (current() && action.startsWith('copy')) {
        setNotice({ text: action === 'copyFile' ? (zh ? '已复制文件，可粘贴副本' : 'File copied. Paste to create a copy.') : (zh ? '已复制到剪贴板' : 'Copied to clipboard') })
      }
    } catch (err) {
      if (!current()) return
      if (action === 'openPreferred' && ticket.entry) {
        if (errorCode(err) === 'BUILTIN_PREVIEW') return builtin(ticket)
        if (errorCode(err) === 'ASK_EACH_TIME') { remember(); setChoice(ticket); return }
      }
      fail(proof.folderId, err)
    }
  }

  const resolve = async (sources: ReferenceSource[], action: RequestAction, entry?: ExternalEntry, held?: () => boolean) => {
    setNotice(undefined)
    const ids = [...new Set(sources.map(item => item.folderId))]
    const tokens = ids.map(id => access.current.get(id))
    const epoch = generation.current
    const authorized = () => generation.current === epoch && ids.every((id, i) => !!tokens[i] && access.current.get(id) === tokens[i])
    const current = () => authorized() && latest.current.revision === revision
    if (!sources.length || !current()) return
    let folder = sources[0]!.folderId
    try {
      if (sources.length > 100) throw { code: 'TOO_MANY_ITEMS' }
      // 菜单、快捷键、列表和批量操作在用户发起时一并固定预览身份，不随异步解析改变。
      const bindings = sources.map(source => entry?.proof ??
        (source.kind === 'file' ? latest.current.fileBinding(source) : undefined))
      if (bindings.includes(null)) throw { code: 'UNVERIFIED' }
      const proofs: HubResolvedTarget[] = []
      for (const [index, source] of sources.entries()) {
        folder = source.folderId
        const binding = bindings[index]
        const prior = binding instanceof Promise ? await binding : binding
        if (!current()) return
        if (prior === null) throw { code: 'UNVERIFIED' }
        if (prior && (prior.spaceId !== spaceId || prior.projectId !== projectId || prior.folderId !== folder ||
            prior.kind !== source.kind)) throw { code: 'STALE_SESSION' }
        const proof = prior?.revision === revision ? prior : await hubTargetResolve(session, {
          spaceId, projectId, folderId: folder, expectedRevision: revision, kind: source.kind,
          selector: prior ? { by: 'record', stableId: prior.stableId } : { by: 'entry', relPath: source.relPath },
        })
        // 抽屉已取证时也留出一次取消机会，已经松开的拖动不发给系统。
        if (held && prior?.revision === revision) await Promise.resolve()
        if (!current() || (held && !held())) return
        if (proof.spaceId !== spaceId || proof.projectId !== projectId || proof.folderId !== folder ||
            proof.kind !== source.kind || proof.revision !== revision ||
            JSON.stringify(proof.relPath) !== JSON.stringify(source.relPath) ||
            (entry?.expectedCatalogRevision && entry.expectedCatalogRevision !== proof.catalogRevision)) {
          throw { code: 'RESCAN_REQUIRED' }
        }
        proofs.push(proof)
      }
      if (proofs.length === 1) return deliver({ proof: proofs[0]!, current, authorized, entry }, action)
      if (action !== 'copyName' && action !== 'copyPath' && action !== 'copyRelativePath') return
      try {
        await hubExternalCopyText(session, proofs, action)
      } catch (err) {
        // 批量回执不携带失败根。只读核验每个原记录，不重发复制或猜测最后一项。
        if (ids.length === 1 || !revoked.has(String(errorCode(err)))) throw err
        const failures = new Map<string, string>()
        for (const proof of proofs) {
          if (!current()) return
          if (failures.has(proof.folderId)) continue
          try {
            const checked = await hubTargetResolve(session, {
              spaceId, projectId, folderId: proof.folderId, expectedRevision: revision, kind: proof.kind,
              selector: { by: 'record', stableId: proof.stableId },
            })
            if (proof.catalogRevision !== checked.catalogRevision || JSON.stringify(proof.relPath) !== JSON.stringify(checked.relPath)) {
              failures.set(proof.folderId, 'RESCAN_REQUIRED')
            }
          } catch (cause) {
            failures.set(proof.folderId, String(errorCode(cause)))
          }
        }
        if (!current()) return
        for (const [id, code] of failures) latest.current.invalidate(id, code)
        const message = messages[String(errorCode(err))] ?? messages.EXTERNAL_FAILED!
        setNotice({ text: message[zh ? 0 : 1], error: true })
        return
      }
      if (current()) setNotice({ text: zh ? `已复制 ${proofs.length} 项` : `Copied ${proofs.length} items` })
    } catch (err) {
      if (current()) fail(folder, err)
    }
  }
  const run = (source: ReferenceSource, action: RequestAction) => { void resolve([source], action) }
  const file = (folderId: string, entry: ExternalEntry, action: RequestAction, held?: () => boolean) => {
    void resolve([{ folderId, kind: 'file', relPath: entry.relPath }], action, entry, held)
  }
  const reference = (proof: HubResolvedTarget, action: RequestAction) => {
    const name = proof.relPath.at(-1) ?? ''
    if (proof.kind === 'file') {
      file(proof.folderId, { proof, name, kind: 'file', relPath: proof.relPath, ext: name.split('.').at(-1) ?? '',
        sizeBytes: null, childCount: null, modifiedAt: null }, action)
    } else {
      void resolve([proof], action, { proof, name, kind: 'folder', relPath: proof.relPath, ext: '',
        sizeBytes: null, childCount: null, modifiedAt: null })
    }
  }
  const copy = (items: ReferenceSource[], action: CopyTextAction) => { void resolve(items, action) }
  const close = () => setChoice(undefined)
  const feedback = <>
    {notice && <div className="hub-preview-subbar" role={notice.error ? 'alert' : 'status'}>
      <span>{notice.text}</span>
      <button type="button" className="hub-icon-btn" aria-label={zh ? '关闭提示' : 'Dismiss message'} onClick={() => setNotice(undefined)}><X size={14} /></button>
    </div>}
    {choice && <div className="hub-modal-backdrop" onKeyDown={e => {
      e.stopPropagation()
      if (e.key === 'Escape' && !e.nativeEvent.isComposing) { e.preventDefault(); close() }
    }}>
      <div className="hub-modal" style={{ maxWidth: 360 }} ref={panel} role="dialog" aria-modal="true" aria-label={zh ? '打开方式' : 'Open with'}>
        <div className="hub-modal-header"><strong>{zh ? '打开方式' : 'Open with'}</strong></div>
        <div className="hub-modal-body" style={{ display: 'grid', gap: 8 }}>
          <button type="button" className="hub-btn" onClick={() => { close(); builtin(choice) }}>{zh ? '内置预览' : 'Built-in preview'}</button>
          <button type="button" className="hub-btn" onClick={() => { close(); void deliver(choice, 'open') }}>{zh ? '系统默认打开' : 'System default'}</button>
          <button type="button" className="hub-btn" onClick={() => { close(); void deliver(choice, 'openWith') }}>{zh ? '选择应用打开…' : 'Choose an app…'}</button>
        </div>
        <div className="hub-modal-footer"><button type="button" className="hub-btn" onClick={close}>{zh ? '取消' : 'Cancel'}</button></div>
      </div>
    </div>}
  </>
  return { previews, feedback, fileBinding: (source: ReferenceSource) => latest.current.fileBinding(source), run, file, copy, reference, choosing: !!choice }
}

// 单独的副本手柄，不改变节点在画布内拖到目录、主题或空白处的语义。
export function ExternalFileTools({ zh, perform }: {
  zh: boolean; perform: (action: 'dragOut' | 'openWith' | 'copyFile', held?: () => boolean) => void
}) {
  const gesture = useRef<{ pointer: number; x: number; y: number; sent: boolean } | null>(null)
  const release = () => { gesture.current = null }
  useLayoutEffect(() => {
    window.addEventListener('blur', release)
    return () => { release(); window.removeEventListener('blur', release) }
  }, [])
  const label = zh ? '拖出副本' : 'Drag a copy out'
  return <>
    <button type="button" className="hub-btn hub-btn--sm" onClick={() => perform('openWith')}>{zh ? '选择应用打开…' : 'Choose an app…'}</button>
    <button type="button" className="hub-btn hub-btn--sm" onClick={() => perform('copyFile')}>{zh ? '复制文件' : 'Copy file'}</button>
    <span className="hub-btn hub-btn--sm" style={{ cursor: 'grab', touchAction: 'none', userSelect: 'none' }}
      title={zh ? '按住并拖到其他应用，保留原件' : 'Drag to another app. The original stays here.'}
      onPointerDown={e => {
        if (e.button !== 0 || e.pointerType === 'touch') return
        e.preventDefault()
        e.currentTarget.setPointerCapture?.(e.pointerId)
        gesture.current = { pointer: e.pointerId, x: e.clientX, y: e.clientY, sent: false }
      }}
      onPointerMove={e => {
        const held = gesture.current
        if (!held || held.sent || held.pointer !== e.pointerId || !(e.buttons & 1)) return
        if (Math.hypot(e.clientX - held.x, e.clientY - held.y) < 5) return
        held.sent = true
        perform('dragOut', () => gesture.current === held)
      }}
      onPointerCancel={release} onPointerUp={release} onLostPointerCapture={release}>
      <GripVertical size={13} />{label}
    </span>
  </>
}
