import { useId, useLayoutEffect, useRef, useState } from 'react'
import { ArrowLeft, Save } from 'lucide-react'
import { errorCode } from '../bridge/errors'
import { exportCanvasShare, previewCanvasShare, runCanvasShareRequest, type CanvasShareQuery, type CanvasShareScope, type SharePreview } from '../bridge/hubCanvasShare'
import { visibleKeysForShare, type ShareDirectory } from './canvasShareOptions'
import { versionLabels } from './versions/useVisibleVersions'
import './canvasShare.css'

type Translate = (cn: string, en: string) => string
export type CanvasShareCapture = Pick<CanvasShareQuery, 'spaceId' | 'projectId' | 'expectedRevision' | 'visibleKeys'> & {
  epoch: number
  folderIds: string[]
  choices: string[]
  aliases: ReadonlyMap<string, string>
  selected: string[]
  focused?: string
}

export function captureShareDirectories(stage: HTMLElement, allowed: (folderId: string) => boolean): ShareDirectory[] {
  const visibility = new Map<HTMLElement, boolean>()
  function visible(element: HTMLElement): boolean {
    const cached = visibility.get(element)
    if (cached !== undefined) return cached
    const style = window.getComputedStyle(element)
    const shown = !element.hidden && style.display !== 'none' &&
      style.visibility !== 'hidden' && style.visibility !== 'collapse' &&
      (element === stage || !!element.parentElement && visible(element.parentElement))
    visibility.set(element, shown)
    return shown
  }
  return [...stage.querySelectorAll<HTMLElement>('[data-share-directory]')].flatMap(node => {
    const id = node.dataset.shareDirectory
    const folder = node.dataset.shareFolder
    return id && folder && allowed(folder) && visible(node) ? [{ id, folderId: folder }] : []
  })
}

type Props = {
  session: string
  capture: CanvasShareCapture
  zh: boolean
  blocked: boolean
  busy: boolean
  readOnly: boolean
  back: () => void
  expired: () => void
  stale: () => void
}

const messages: Record<string, [string, string]> = {
  TEXT_ONLY: ['离线 HTML 仅包含文字与关系。', 'The offline HTML contains text and links.'],
  REVIEW_REQUIRED: ['自动筛查可能漏掉敏感文字。请核对标题、正文和关系说明后再另存。', 'Automated screening may miss sensitive text. Review titles, text and relationship labels before saving.'],
  private: ['私密节点', 'Private nodes'],
  internal: ['内部节点', 'Internal nodes'],
  hidden: ['隐藏节点', 'Hidden nodes'],
  unverified: ['未经核实的内容', 'Unverified content'],
  excluded: ['手动排除', 'Excluded manually'],
  link: ['排除的关系', 'Excluded links'],
  note: ['内部备注', 'Internal notes'],
  INVALID_INPUT: ['选择范围已变化，请返回画布重新打开分享。', 'The selection changed. Return to the canvas and reopen sharing.'],
  STALE_REVISION: ['画布已变化，请返回画布重新打开分享。', 'The canvas changed. Return and reopen sharing.'],
  IDENTITY_CHANGED: ['无法核实分享预览，请重新预览。', 'The share preview could not be verified. Preview again.'],
  REPORT_TOO_LARGE: ['范围过大。请选择分支或更小的选区，也可以返回画布收起目录后重试。',
    'The scope is too large. Choose a branch or a smaller selection, or return to the canvas to collapse folders.'],
  CANCELLED: ['已取消另存。', 'Save cancelled.'],
  TARGET_EXISTS: ['同名文件已存在，请改用其他文件名。', 'A file with this name exists. Choose a different name.'],
  REPORT_EXPORT_INCOMPLETE: ['未能确认完整写入，请检查保存位置。', 'The write could not be confirmed. Check the destination.'],
  REPORT_UNAVAILABLE: ['当前环境暂无法另存离线 HTML。', 'Saving offline HTML is unavailable here.'],
}

function label(value: string, t: Translate, fallback: string) {
  return Object.hasOwn(messages, value) ? t(...messages[value]!) : fallback
}

export function CanvasShare({ session, capture, zh, blocked, busy, readOnly, back, expired, stale }: Props) {
  const t: Translate = (cn, en) => zh ? cn : en
  const [mode, setMode] = useState<CanvasShareScope>('all')
  const [branch, setBranch] = useState(capture.focused ?? '')
  const [selection, setSelection] = useState(capture.selected)
  const [masks, setMasks] = useState(new Set<string>())
  const [exclusions, setExclusions] = useState(new Set<string>())
  const [concealed, setConcealed] = useState(new Set<string>())
  const [approvedNames, setApprovedNames] = useState(new Map<string, string>())
  const [scopeEnabled, setScopeEnabled] = useState(false)
  const [preview, setPreview] = useState<SharePreview>()
  const [working, setWorking] = useState<'preview' | 'save'>()
  const [feedback, setFeedback] = useState<{ error?: string; saved?: string }>()
  const token = useRef(0)
  const pending = useRef(false)
  const firstRequested = useRef(false)
  const savingId = useRef<{ previewId: string; operationId: string } | undefined>(undefined)
  const titleId = useId()
  const title = useRef<HTMLHeadingElement>(null)
  const previewTitle = useRef<HTMLHeadingElement>(null)
  const status = useRef<HTMLParagraphElement>(null)
  const locked = blocked || busy || !!working
  const keys = mode === 'branch' && branch ? [branch] : mode === 'selection' ? selection : []
  const options = versionLabels(capture.choices.map(id => ({
    id,
    name: exclusions.has(id) ? t('已排除节点', 'Excluded node')
      : masks.has(id) || concealed.has(id) ? t('已打码节点', 'Masked node')
      : approvedNames.get(id) ?? t('受限节点', 'Restricted node'),
  })))
  const directoryOption = new Map(capture.visibleKeys.map((key, index) => [key, 'directory-option-' + index]))
  const directoryKey = new Map([...directoryOption].map(([key, value]) => [value, key]))
  const canPreview = !scopeEnabled || mode === 'all' || keys.length > 0
  const scope = { spaceId: capture.spaceId, projectId: capture.projectId, expectedRevision: capture.expectedRevision }

  useLayoutEffect(() => {
    title.current?.focus()
    return () => {
      token.current++
      pending.current = false
      firstRequested.current = false
    }
  }, [])
  useLayoutEffect(() => {
    if (blocked) {
      token.current++
      pending.current = false
      firstRequested.current = false
      savingId.current = undefined
      setScopeEnabled(false)
      setApprovedNames(new Map())
      setPreview(undefined)
      setWorking(undefined)
      setFeedback(undefined)
    } else if (!busy && !firstRequested.current) {
      firstRequested.current = true
      review()
    }
    // 每次打开（或恢复授权）只自动核验一次全图。后续预览由用户触发。
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [blocked, busy])
  useLayoutEffect(() => {
    const target = feedback ? status.current : preview ? previewTitle.current : null
    target?.scrollIntoView?.({ block: 'start' })
    target?.focus({ preventScroll: true })
  }, [preview, feedback])

  async function run(phase: 'preview' | 'save', work: (current: () => boolean) => Promise<void>) {
    if (locked || pending.current) return
    pending.current = true
    const currentToken = ++token.current
    const current = () => currentToken === token.current
    setFeedback(undefined)
    setWorking(phase)
    try {
      await runCanvasShareRequest(async () => {
        if (current()) await work(current)
      })
    } catch (error) {
      if (current()) {
        if (phase === 'preview') setApprovedNames(new Map())
        const code = String(errorCode(error) ?? 'UNKNOWN')
        if (phase === 'preview' && code === 'REPORT_TOO_LARGE') setScopeEnabled(true)
        if (code === 'STALE_SESSION') expired()
        if (code === 'STALE_REVISION' || code === 'OPERATION_CONFLICT') {
          clearPreview()
          stale()
        }
        setFeedback({ error: code })
      }
    } finally {
      if (current()) {
        pending.current = false
        setWorking(undefined)
      }
    }
  }

  function clearPreview() {
    savingId.current = undefined
    setPreview(undefined)
    setFeedback(undefined)
  }

  function review(nextMasks = masks, nextExclusions = exclusions) {
    if (!canPreview || locked || pending.current) return
    clearPreview()
    const requestScope = scopeEnabled ? mode : 'all'
    const requestedKeys = scopeEnabled ? keys : []
    void run('preview', async current => {
      const result = await previewCanvasShare(session, {
        ...scope, scope: requestScope, keys: requestedKeys,
        visibleKeys: visibleKeysForShare(requestScope, requestedKeys, capture.visibleKeys),
        excludeKeys: [...nextExclusions], maskKeys: [...nextMasks],
      })
      if (!current()) return
      const nodes = result.nodes.map(node => ({
        ...node, sourceKey: capture.aliases.get(node.sourceKey) ?? node.sourceKey,
      }))
      const maskedIds = new Set(nodes.filter(node => node.masked).map(node => node.id))
      if (new Set(nodes.map(node => node.sourceKey)).size !== nodes.length ||
        result.links.some(link => maskedIds.has(link.fromId) || maskedIds.has(link.toId))) {
        throw { code: 'IDENTITY_CHANGED' }
      }
      setApprovedNames(previous => {
        const next = new Map(previous)
        for (const node of nodes) {
          if (node.masked) next.delete(node.sourceKey)
          else next.set(node.sourceKey, node.title || t('无标题', 'Untitled'))
        }
        return next
      })
      setScopeEnabled(true)
      setConcealed(previous => {
        const next = new Set(previous)
        for (const node of nodes) {
          if (node.masked) next.add(node.sourceKey)
          else next.delete(node.sourceKey)
        }
        return next
      })
      setPreview({ ...result, nodes })
    })
  }

  function update(change: 'mask' | 'exclude', key: string, apply: boolean) {
    const values = new Set(change === 'mask' ? masks : exclusions)
    if (apply) {
      values.add(key)
      setConcealed(previous => new Set(previous).add(key))
    } else values.delete(key)
    if (change === 'mask') {
      setMasks(values)
      review(values, exclusions)
    } else {
      setExclusions(values)
      review(masks, values)
    }
  }

  function save() {
    if (!preview?.canExport || readOnly) return
    const { previewId } = preview
    void run('save', async current => {
      if (savingId.current?.previewId !== previewId) savingId.current = { previewId, operationId: crypto.randomUUID() }
      const file = await exportCanvasShare(session, previewId, {
        spaceId: capture.spaceId, expectedRevision: capture.expectedRevision, operationId: savingId.current.operationId,
      })
      if (current()) {
        clearPreview()
        setFeedback({ saved: file })
      }
    })
  }

  return <section className="hub-page canvas-share" aria-labelledby={titleId}>
    <header className="hub-topbar">
      <div className="share-actions">
        <button className="hub-btn hub-btn--ghost" type="button" disabled={working === 'save'} onClick={back}>
          <ArrowLeft size={16} />{t('返回画布', 'Back to canvas')}
        </button>
        <h1 className="hub-title" id={titleId} ref={title} tabIndex={-1}>{t('离线分享', 'Offline share')}</h1>
      </div>
    </header>
    {blocked ? <p className="share-message" role="alert">{t('画布已变化，请返回画布重新打开分享。', 'The canvas changed. Return and reopen sharing.')}</p>
      : <>
        <section className="share-panel">
          <fieldset className="share-fields" disabled={locked || !scopeEnabled}>
            <label>{t('分享范围', 'Share scope')}<select className="hub-select" value={mode} onChange={e => {
              if (locked || !scopeEnabled) return
              setMode(e.target.value as CanvasShareScope)
              clearPreview()
            }}>
              <option value="all">{t('全图', 'Entire canvas')}</option>
              <option value="branch">{t('分支', 'Branch')}</option>
              <option value="selection">{t('选区', 'Selection')}</option>
            </select></label>
            {mode === 'branch' && <label>{t('分支节点', 'Branch node')}<select className="hub-select" value={directoryOption.get(branch) ?? branch}
              onChange={e => {
                if (locked || !scopeEnabled) return
                setBranch(directoryKey.get(e.target.value) ?? e.target.value)
                clearPreview()
              }}>
              <option value="">{t('请选择分支', 'Choose a branch')}</option>
              {[...options].map(([key, name]) => <option key={key} value={directoryOption.get(key) ?? key}>{name}</option>)}
            </select></label>}
          </fieldset>
          {mode === 'selection' && <fieldset className="share-selection" disabled={locked || !scopeEnabled}>
            <legend>{t('选区节点', 'Selection nodes')}</legend>
            {[...options].map(([key, name]) => <label key={key}>
              <input type="checkbox" checked={selection.includes(key)} onChange={e => {
                if (locked || !scopeEnabled) return
                setSelection(e.target.checked ? [...selection, key] : selection.filter(item => item !== key))
                clearPreview()
              }} />
              <span>{name}</span>
            </label>)}
            {!options.size && <p>{t('当前画布没有可选节点。', 'There are no selectable nodes on this canvas.')}</p>}
          </fieldset>}
          <div className="share-actions">
            <button className="hub-btn hub-btn--primary" type="button" disabled={locked || !canPreview}
              onClick={() => review()}>{t('生成分享预览', 'Preview share')}</button>
            {working === 'preview' && <span role="status">{t('正在核验预览…', 'Verifying preview…')}</span>}
          </div>
        </section>
        {(masks.size > 0 || exclusions.size > 0) && <section className="share-panel">
          <h2>{t('手动脱敏', 'Manual redactions')}</h2>
          {[...masks].map(key => <div className="share-actions" key={key}>
            <span>{options.get(key) ?? t('已打码节点', 'Masked node')}</span>
            <button className="hub-btn" type="button" disabled={locked} onClick={() => update('mask', key, false)}>
              {t('撤销手动打码', 'Undo manual mask')}
            </button>
          </div>)}
          {[...exclusions].map(key => <div className="share-actions" key={key}>
            <span>{options.get(key) ?? t('已排除节点', 'Excluded node')}</span>
            <button className="hub-btn" type="button" disabled={locked} onClick={() => update('exclude', key, false)}>
              {t('撤销手动排除', 'Undo manual exclusion')}
            </button>
          </div>)}
        </section>}
        {preview && <section className="share-panel">
          <h2 ref={previewTitle} tabIndex={-1}>{t('脱敏预览', 'Redacted preview')}</h2>
          {preview.warnings.map(warning => <p key={warning}>{label(warning, t, t('请核对将要分享的内容。', 'Review the content you plan to share.'))}</p>)}
          {preview.exclusions.length > 0 && <section className="share-exclusions">
            <h3>{t('排除清单', 'Exclusions')}</h3>
            <ul>{preview.exclusions.map(({ reason, count }) => <li key={reason}>
              {label(reason, t, t('其他排除项', 'Other exclusions'))} · {count}
            </li>)}</ul>
          </section>}
          <ShareContents preview={preview} t={t} locked={locked} update={update} />
          {!preview.canExport && <p>{t('这个范围没有可分享的节点。', 'There are no shareable nodes in this scope.')}</p>}
          <div className="share-actions">
            <button className="hub-btn hub-btn--primary" type="button" disabled={locked || readOnly || !preview.canExport} onClick={save}>
              <Save size={15} />{t('另存离线 HTML', 'Save offline HTML')}
            </button>
            {readOnly && <p>{t('当前工作台为只读。', 'This workbench is read-only.')}</p>}
            {working === 'save' && <span role="status">{t('正在另存…', 'Saving…')}</span>}
          </div>
        </section>}
      </>}
    {feedback?.error && <p className="share-message" ref={status} tabIndex={-1} role={feedback.error === 'CANCELLED' ? 'status' : 'alert'}>
      {label(feedback.error, t, t('操作未能完成，请重新检查。', 'The operation could not complete. Check the details and try again.'))}
    </p>}
    {feedback?.saved && <p ref={status} tabIndex={-1} role="status">{t('已另存', 'Saved')} · {feedback.saved}</p>}
  </section>
}

function ShareContents({ preview, t, locked, update }: {
  preview: SharePreview
  t: Translate
  locked: boolean
  update: (change: 'mask' | 'exclude', key: string, apply: boolean) => void
}) {
  const names = new Map(preview.nodes.map(node => [
    node.id, node.masked ? t('已隐去', 'Redacted') : node.title || t('无标题', 'Untitled'),
  ]))
  return <>
    <ul className="share-nodes">{preview.nodes.map(node => {
      const name = names.get(node.id)!
      return <li key={node.id}>
        <div>
          {node.parentId && <p className="share-parent">{names.get(node.parentId)}</p>}
          <h3>{name}</h3>
          {node.content && <p>{node.content}</p>}
          {node.masked && <span className="share-parent">{t('已打码', 'Masked')}</span>}
        </div>
        <div className="share-actions">
          {!node.masked && <button className="hub-btn" type="button" disabled={locked}
            aria-label={t('打码 ', 'Mask ') + name} onClick={() => update('mask', node.sourceKey, true)}>{t('打码', 'Mask')}</button>}
          <button className="hub-btn" type="button" disabled={locked}
            aria-label={t('排除 ', 'Exclude ') + name} onClick={() => update('exclude', node.sourceKey, true)}>{t('排除', 'Exclude')}</button>
        </div>
      </li>
    })}</ul>
    {!!preview.links.length && <section className="share-links">
      <h3>{t('关系', 'Relationships')}</h3>
      <ul>{preview.links.map((link, index) => <li key={index}>
        {names.get(link.fromId)} → {names.get(link.toId)}{link.label && ` · ${link.label}`}
      </li>)}</ul>
    </section>}
  </>
}
