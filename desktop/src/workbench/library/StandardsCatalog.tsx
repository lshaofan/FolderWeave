import { useLayoutEffect, useMemo, useRef, useState } from 'react'
import { ArrowLeft } from 'lucide-react'
import type { HubLibraryItem } from '../../bridge/hub'
import { errorCode } from '../../bridge/errors'
import { standardsApply, standardsPreview, type StandardPreview } from '../../bridge/standards'
import type { StandardProps } from './StandardTracking'
import { standardLabels, standardMessage, statuses } from './standardsModel'
import './standards.css'

function dates(item: HubLibraryItem, zh: boolean) {
  return [
    item.date && (zh ? '发布日期 ' : 'Published ') + item.date,
    item.effectiveDate && (zh ? '实施日期 ' : 'Effective date ') + item.effectiveDate,
    item.expiryDate && (zh ? '失效日期 ' : 'Expiry date ') + item.expiryDate,
  ]
}

function example(zh: boolean) {
  return JSON.stringify({
    version: 1,
    sourceName: zh ? '本地规范示例' : 'Sample catalog',
    entries: [
      { standardCode: 'EX-01', title: zh ? '示例旧版' : 'Previous edition', supersededByCode: 'EX-02' },
      { standardCode: 'EX-02', title: zh ? '示例新版' : 'New edition', issuer: zh ? '示例单位' : 'Example issuer',
        publishedDate: '2024-01-01', effectiveDate: '2024-06-01', expiryDate: '2028-12-31',
        validity: 'active', notes: zh ? '示例附注' : 'Sample note', tags: [zh ? '示例' : 'Sample'] },
    ],
  }, null, 2)
}

async function readCatalog(file: File) {
  if (!file.size || file.size > 1024 * 1024) throw { code: file.size ? 'STANDARDS_LIMIT' : 'BAD_FILE' }
  const bytes = await new Promise<ArrayBuffer>((resolve, reject) => {
    const reader = new FileReader()
    reader.onerror = reader.onabort = () => reject({ code: 'BAD_FILE' })
    reader.onload = () => resolve(reader.result as ArrayBuffer)
    reader.readAsArrayBuffer(file)
  })
  try { return new TextDecoder('utf-8', { fatal: true }).decode(bytes) }
  catch { throw { code: 'BAD_FILE' } }
}
export function StandardsCatalog({ session, state, zh, save, readOnly, busy, back, open, stale, expired }: StandardProps) {
  const [preview, setPreview] = useState<StandardPreview>()
  const [fileName, setFileName] = useState('')
  const [failure, setFailure] = useState('')
  const [phase, setPhase] = useState<'select' | 'loading' | 'saving' | 'done'>('select')
  const [base] = useState({ spaceId: state.spaceId, expectedRevision: state.revision })
  const initial = useRef(new Map(state.libraryItems.map(item => [item.id, item])))
  const previousLabels = useMemo(() => standardLabels([...initial.current.values()]), [])
  const changed = state.spaceId !== base.spaceId || state.revision !== base.expectedRevision
  const complete = phase === 'done'
  const attempt = useRef(0)
  const body = useRef<HTMLDivElement>(null)
  const title = useRef<HTMLHeadingElement>(null)
  const labels = useMemo(() => {
    const map = new Map(initial.current)
    for (const item of preview?.items ?? []) map.set(item.id, item)
    return standardLabels([...map.values()])
  }, [preview])
  useLayoutEffect(() => () => { attempt.current++ }, [])
  useLayoutEffect(() => {
    if (body.current) body.current.scrollTop = 0
    title.current?.focus({ preventScroll: true })
  }, [complete, preview])
  async function choose(file: File) {
    if (changed || busy || readOnly) return
    const id = ++attempt.current
    setFailure('')
    setPreview(undefined)
    setFileName(file.name)
    setPhase('loading')
    try {
      const text = await readCatalog(file)
      if (id !== attempt.current) return
      const reply = await standardsPreview(session, { ...base, text })
      if (id !== attempt.current) return
      if (!reply?.previewId || !Array.isArray(reply.items) || reply.items.length > 500) throw { code: 'INVALID_INPUT' }
      setPreview(reply)
    } catch (err) {
      if (id !== attempt.current) return
      const code = String(errorCode(err) ?? 'UNKNOWN')
      if (code === 'STALE_SESSION') expired()
      if (code === 'STALE_REVISION') stale()
      setFailure(code)
    } finally {
      if (id === attempt.current) setPhase('select')
    }
  }
  async function submit() {
    if (!preview?.items.length || busy || changed || readOnly || failure || phase !== 'select') return
    const id = ++attempt.current
    setPhase('saving')
    const ok = await save(base.expectedRevision, guard => standardsApply(session, preview.previewId, guard), setFailure)
    if (attempt.current !== id) return
    setPhase(ok ? 'done' : 'select')
    if (!ok) setFailure(code => code || 'UNKNOWN')
  }
  return <div className="hub-page standards-page" data-search-dirty={!!preview && !complete}>
    <header className="standards-header">
      <button className="hub-btn" disabled={phase === 'saving'} onClick={back}><ArrowLeft size={15}/>{zh ? '返回资料库' : 'Back to library'}</button>
      <h1 ref={title} tabIndex={-1}>{complete ? zh ? '规范目录已导入' : 'Catalog imported' : zh ? '导入规范目录' : 'Import standards catalog'}</h1>
      {preview && !complete && <button className="hub-btn hub-btn--primary" onClick={() => void submit()}
        disabled={busy || readOnly || changed || !!failure || phase !== 'select' || !preview.items.length}>
        {zh ? '确认导入 ' + preview.items.length + ' 条' : 'Confirm import · ' + preview.items.length}</button>}
    </header>
    <div ref={body} className="standards-body">
      {!complete && <>
        <div className="standard-toolbar">
          <label className="hub-btn standard-file">{zh ? '选择 JSON 文件' : 'Choose JSON file'}
            <input type="file" accept=".json,application/json" disabled={readOnly || changed || busy}
              onChange={e => {
                const file = e.target.files?.[0]
                e.target.value = ''
                if (file) void choose(file)
              }}/>
          </label>
          <span>{fileName}</span>
        </div>
        <p>{zh ? '本机 UTF-8 JSON 目录，最多 500 条、1 MiB。按编号核对资料，导入不会替换已有引用。'
          : 'Local UTF-8 JSON, up to 500 entries and 1 MiB. Codes identify records. References stay unchanged.'}</p>
        <details className="standard-example">
          <summary>{zh ? 'JSON 示例' : 'JSON example'}</summary>
          <p>{zh ? '复制示例并保存为 .json 文件。新资料未指定效力时为未核验。已有资料保留本机附注和标签。'
            : 'Copy the example into a .json file. New items default to unverified. Existing notes and tags are kept.'}</p>
          <pre tabIndex={0}>{example(zh)}</pre>
        </details>
        {phase === 'loading' && <p role="status">{zh ? '正在核对目录…' : 'Checking catalog…'}</p>}
        {(failure || (changed && phase !== 'saving')) && <p role="alert">{standardMessage(changed ? 'STALE_REVISION' : failure, zh)}</p>}
      </>}
      {preview && <>
        <h2>{preview.sourceName}</h2>
        <p>{zh ? '新增' : 'New'} {preview.createdCount} · {zh ? '更新' : 'Updated'} {preview.updatedCount} · {zh ? '替代关系' : 'Successor links'} {preview.linkedSupersessions}</p>
        {preview.items.map(item => {
          const old = initial.current.get(item.id)
          return <section className="standard-catalog-row" key={item.id}>
            <div className="standard-toolbar">
              <strong>{labels.get(item.id)}</strong>
              {complete ? <button className="hub-btn" onClick={() => open(item.id)}>{zh ? '查看资料' : 'View item'}</button>
                : <span>{old ? zh ? '更新' : 'Update' : zh ? '新增' : 'New'}</span>}
            </div>
            {old && !complete && <p>{zh ? '原记录' : 'Previous'} · {[old.title, old.sourceOrg, ...dates(old, zh),
              statuses[old.validity]?.[zh ? 0 : 1], old.supersededById && previousLabels.get(old.supersededById)].filter(Boolean).join(' · ')}</p>}
            {!complete && old?.supersededById && old.supersededById !== item.supersededById && <div>
              {zh ? '原替代关系将解除' : 'Successor link to remove'} · {previousLabels.get(old.id)} → {previousLabels.get(old.supersededById) ?? (zh ? '不可用' : 'Unavailable')}
            </div>}
            <div>{[statuses[item.validity]?.[zh ? 0 : 1], item.sourceOrg, ...dates(item, zh)].filter(Boolean).join(' · ')}</div>
            {!old && item.notes && <div className="standard-notes">{zh ? '附注' : 'Notes'} · {item.notes}</div>}
            {!old && !!item.tags?.length && <div>{zh ? '标签' : 'Tags'} · {item.tags.join(' · ')}</div>}
            {item.supersededById && <div>{zh ? '被替代为' : 'Superseded by'} · {labels.get(item.supersededById) ?? (zh ? '不可用' : 'Unavailable')}</div>}
          </section>
        })}
      </>}
    </div>
  </div>
}
