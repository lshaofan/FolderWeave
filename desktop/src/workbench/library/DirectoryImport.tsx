import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import { ArrowLeft, FolderOpen, FolderInput } from 'lucide-react'
import { errorCode } from '../../bridge/errors'
import type { HubState } from '../../bridge/hub'
import { libraryApply, libraryPick, libraryPreview, type LibraryChoice, type LibraryPick,
  type LibraryPreview, type LibraryReceipt, type LibrarySave } from '../../bridge/libraryImport'
import { versionLabels } from '../versions/useVisibleVersions'
import { group, importError, makeBatch, summary } from './importModel'
import './library.css'

type Props = {
  session: string; state: HubState; save: LibrarySave; busy: boolean; zh: boolean
  back: (itemId?: string) => void; stale: () => void; expired: () => void
}
const perPage = 50
const size = (bytes: number) => bytes < 1024 ? bytes + ' B'
  : bytes < 1024 * 1024 ? (bytes / 1024).toFixed(1) + ' KiB' : (bytes / 1024 / 1024).toFixed(1) + ' MiB'

export function DirectoryImport({ session, state, save, busy, zh, back, stale, expired }: Props) {
  const [base] = useState({ spaceId: state.spaceId, expectedRevision: state.revision })
  const [preview, setPreview] = useState<LibraryPreview>()
  const [selected, setSelected] = useState(new Map<string, string>())
  const [choices, setChoices] = useState<LibraryChoice[]>([])
  const [managed, setManaged] = useState<LibraryPick>()
  const [projects, setProjects] = useState<string[]>([])
  const [receipt, setReceipt] = useState<LibraryReceipt[]>()
  const [loading, setLoading] = useState<'pick' | 'scan' | 'apply'>()
  const [failure, setFailure] = useState('')
  const [invalidated, setInvalidated] = useState(false)
  const [page, setPage] = useState(0)
  const [filter, setFilter] = useState('all')
  const body = useRef<HTMLDivElement>(null)
  const heading = useRef<HTMLHeadingElement>(null)
  const token = useRef(0)
  const existing = useMemo(() => new Map(state.libraryItems.map(item => [item.id, item])), [state.libraryItems])
  const labels = useMemo(() => versionLabels(state.projects), [state.projects])
  const batch = preview && summary(preview, selected, choices)
  const index = useMemo(() => new Map(preview?.items.map((item, i) => [item.rowId, i])), [preview])
  const visible = useMemo(() => {
    const rows = preview?.items ?? []
    const repeated = new Set(rows.map(row => row.duplicateOf).filter(Boolean))
    return rows.filter(row => filter === 'all' || (filter === 'sameName' && row.sameNameConflict) ||
      (filter === 'duplicate' && repeated.has(group(row))) || (filter === 'existing' && row.existingItemId))
  }, [preview, filter])
  const changed = base.spaceId !== state.spaceId || base.expectedRevision !== state.revision
  const locked = busy || !!loading
  const expiredPreview = invalidated || changed

  useLayoutEffect(() => () => { token.current++ }, [])
  useEffect(() => {
    if (!changed || receipt || loading === 'apply') return
    token.current++
    setLoading(undefined)
    setFailure('STALE_REVISION')
  }, [changed, receipt, loading])
  useLayoutEffect(() => {
    if (body.current) body.current.scrollTop = 0
    heading.current?.focus({ preventScroll: true })
  }, [preview, receipt, page])

  async function choose(purpose: 'source' | 'managed', drop = false) {
    if (locked || changed) return
    const id = ++token.current
    setLoading('pick')
    try {
      const result = await libraryPick(session, { ...base, purpose, ...(drop && { drop }) })
      if (!result || id !== token.current) return
      setFailure('')
      if (purpose === 'managed') { setManaged(result); return }
      setPreview(undefined)
      setManaged(undefined)
      setProjects([])
      setLoading('scan')
      const next = await libraryPreview(session, { ...base, sourcePickId: result.pickId })
      if (id !== token.current) return
      const batch = makeBatch(next, existing)
      setSelected(batch.selected)
      setChoices(batch.choices)
      setInvalidated(false)
      setPreview(next)
      setFilter('all')
      setPage(0)
    } catch (error) {
      if (id !== token.current) return
      const code = String(errorCode(error) ?? 'UNKNOWN')
      if (code === 'STALE_SESSION') expired()
      if (code === 'STALE_REVISION') stale()
      if (code !== 'CANCELLED') {
        if (code !== 'DROP_UNAVAILABLE') setInvalidated(true)
        setFailure(code === 'LIBRARY_LIMIT' ? 'SCAN_LIMIT' : code)
      }
    } finally {
      if (id === token.current) setLoading(undefined)
    }
  }

  const invalid = !batch?.items.length || batch.invalid || batch.tooLarge || (batch.managed && !managed) ||
    projects.length > 100 || changed || expiredPreview
  async function submit() {
    if (invalid || locked || !preview || !batch) return
    const id = ++token.current
    const input = { previewId: preview.previewId, items: batch.items, projectIds: projects,
      ...(batch.managed && managed && { managedPickId: managed.pickId }) }
    setFailure('')
    setLoading('apply')
    let results: LibraryReceipt[] | undefined
    let rejection = 'UNKNOWN'
    try {
      const ok = await save(base.expectedRevision, async guard => {
        const reply = await libraryApply(session, input, guard)
        results = reply.items
        return reply.state
      }, code => { rejection = code })
      if (id !== token.current) return
      if (ok && results) setReceipt(results)
      else {
        // 预览失效与提示独立。重新打开选择器失败时，不可因提示发生变化就复用旧凭据。
        setInvalidated(!['INVALID_INPUT', 'DIRECTORY_OVERLAP', 'STORAGE_MODE_CONFLICT', 'LIBRARY_LIMIT'].includes(rejection))
        setFailure(rejection)
      }
    } finally {
      if (id === token.current) setLoading(undefined)
    }
  }
  function edit(i: number, patch: Partial<LibraryChoice>) {
    setChoices(rows => rows.map((row, n) => n === i ? { ...row, ...patch } : row))
  }
  const sourceButtons = <>
    <button className="hub-btn hub-btn--primary" disabled={locked || changed} onClick={() => void choose('source')}>
      <FolderOpen size={15} />{preview ? (zh ? '重新选择来源目录' : 'Choose another source') : (zh ? '选择来源目录' : 'Choose source folder')}
    </button>
    <button className="hub-btn" disabled={locked || changed} onClick={() => void choose('source', true)}>
      <FolderInput size={15} />{zh ? '拖入目录' : 'Drop folder'}</button>
  </>
  const title = receipt ? zh ? '导入结果' : 'Import results' : zh ? '导入目录' : 'Import folder'
  return <div className="hub-page hub-page--flush library-import" data-search-dirty={!!preview && !receipt}>
    <header className="hub-header">
      <button className="hub-btn" onClick={() => back()} disabled={loading === 'apply'}>
        <ArrowLeft size={14} />{zh ? '返回资料库' : 'Back to library'}</button>
      <h1 tabIndex={-1} ref={heading}>{title}</h1>
      {preview && !receipt && <button className="hub-btn hub-btn--primary" disabled={locked || !!invalid} onClick={() => void submit()}>
        {loading === 'apply' ? (zh ? '正在导入…' : 'Importing…') : (zh ? '确认导入 ' + (batch?.items.length ?? 0) + ' 项' : 'Import ' + (batch?.items.length ?? 0) + (batch?.items.length === 1 ? ' item' : ' items'))}</button>}
    </header>
    {failure && <div className="library-alert" role="alert">
      <span>{importError(failure, zh)}</span>
      {expiredPreview && preview && !changed && failure !== 'STALE_REVISION' && <div className="library-actions">{sourceButtons}</div>}
    </div>}
    <div className="library-scroll" ref={body}>
      {receipt && preview ? <section>
        <h2>{preview.sourceName}</h2>
        <p role="status">{zh ? '已导入' : 'Imported'} {new Set(receipt.map(row => row.itemId)).size} {zh ? '份资料' : 'items'} · {receipt.length} {zh ? '个来源' : 'sources'}</p>
        <p>{zh ? '新建' : 'Created'} {receipt.filter(row => row.status === 'created').length} · {zh ? '已关联' : 'Linked'} {receipt.filter(row => row.status === 'linked').length} · {zh ? '已登记' : 'Unchanged'} {receipt.filter(row => row.status === 'unchanged').length}</p>
        <ul className="library-receipts">{receipt.map(row => {
          const original = preview.items[index.get(row.rowId)!]
          const item = existing.get(row.itemId)
          return <li key={row.rowId}>
            <div><strong>{item?.title}</strong><div>{original?.relPath.join(' / ')}</div></div>
            <span>{{ created: zh ? '新建' : 'Created', linked: zh ? '已关联' : 'Linked', unchanged: zh ? '已登记' : 'Unchanged' }[row.status]}</span>
            <button className="hub-btn" disabled={!item} onClick={() => back(row.itemId)}>{zh ? '查看资料' : 'View item'}</button>
          </li>
        })}</ul>
      </section> : <>
        {loading && loading !== 'apply' && <p role="status">{loading === 'scan'
          ? zh ? '正在核对文件内容…' : 'Checking file contents…'
          : zh ? '等待选择目录…' : 'Waiting for folder selection…'}</p>}
        {!preview && !loading && <section className="library-start">
          <h2>{zh ? '从本机目录添加资料' : 'Add files from a local folder'}</h2>
          <p>{zh ? '先预扫，再逐项核对。默认引用原件，不会移动或改写文件。' :
            'Review the scan before importing. References leave the original files in place.'}</p>
          <div className="library-actions">{sourceButtons}</div>
          <small>{zh ? '拖入目录会在 Apple 芯片 Mac 上打开临时接收面板。' :
            'Drop folder opens a temporary drop panel on Apple silicon Macs.'}</small>
        </section>}
        {preview && batch && <fieldset disabled={locked || changed || expiredPreview}>
          <div className="library-toolbar">
            <strong>{preview.sourceName}</strong>
            <span>{preview.items.length} {zh ? '项' : 'files'} · {zh ? '已忽略' : 'Ignored'} {preview.ignored}</span>
          </div>
          <p>{zh ? '新资料均为未核验。同内容只选一项作为主记录，其余来源一并保留。同名不同内容分别登记。' :
            'New items are unverified. Choose one record per file content. Other sources are kept. Different content stays separate.'}</p>
          <div className="library-actions">
            <select className="hub-select" aria-label={zh ? '筛选文件' : 'Filter files'} value={filter}
              onChange={event => { setFilter(event.target.value); setPage(0) }}>
              <option value="all">{zh ? '全部文件' : 'All files'}</option>
              <option value="sameName">{zh ? '同名差异' : 'Name conflicts'}</option>
              <option value="duplicate">{zh ? '相同内容' : 'Duplicate content'}</option>
              <option value="existing">{zh ? '已登记资料' : 'Existing items'}</option>
            </select>
            <button className="hub-btn" onClick={() => setSelected(makeBatch(preview, existing).selected)}>
              {preview.items.length > 100 ? (zh ? '选前 100 组' : 'Select first 100 groups') : (zh ? '全选非重复项' : 'Select unique')}</button>
            <button className="hub-btn" onClick={() => setSelected(new Map())}>{zh ? '清空选择' : 'Deselect all'}</button>
            {!!state.projects.length && <details className="library-projects"><summary>{zh ? '关联项目' : 'Link projects'} ({projects.length})</summary>
              {state.projects.map(project => <label key={project.id}><input type="checkbox" checked={projects.includes(project.id)}
                onChange={e => setProjects(e.target.checked ? [...projects, project.id] : projects.filter(p => p !== project.id))} />
                {labels.get(project.id)}</label>)}</details>}
          </div>
          {!preview.items.length && <p role="status">{zh ? '未找到可导入的文件。' : 'No files to import.'}</p>}
          {!!preview.items.length && !visible.length && <p role="status">{zh ? '没有匹配的文件。' : 'No matching files.'}</p>}
          {visible.slice(page * perPage, (page + 1) * perPage).map(row => {
            const i = index.get(row.rowId)!
            const number = i + 1
            const choice = choices[i]!
            const key = group(row)
            const active = selected.get(key) === row.rowId
            const current = row.existingItemId && existing.get(row.existingItemId)
            const hasCopy = current && current.storageMode === 'managed_copy'
            return <section key={row.rowId} className="library-row" data-selected={active}>
              <div className="library-toolbar">
                <label className="library-source"><input aria-label={zh ? '选用第 ' + number + ' 项' : 'Select item ' + number}
                  type="checkbox" checked={active} onChange={e => {
                    const next = new Map(selected)
                    if (e.target.checked) next.set(key, row.rowId)
                    else next.delete(key)
                    setSelected(next)
                  }} />{number}. {row.relPath.join(' / ')}</label>
                <span>{size(row.size)}</span>
                {row.sameNameConflict && <strong>{zh ? '同名不同内容' : 'Same name, different content'}</strong>}
                {row.duplicateOf && <span>{zh ? '内容同第 ' + (index.get(key)! + 1) + ' 项' : 'Same content as #' + (index.get(key)! + 1)}</span>}
                {current && <span>{zh ? '已登记 · 沿用原资料' : 'Already registered · keep existing details'}</span>}
                {hasCopy && <span>{zh ? '本次仅关联来源，未核验已有托管副本。可在资料详情核验。'
                  : 'Only the source will be linked. The existing managed copy is not verified here. Check it in item details.'}</span>}
                {!active && selected.has(key) && <span>{zh ? '保留来源' : 'Keep source'}</span>}
              </div>
              <div className="library-fields">
                <label>{zh ? '名称' : 'Title'}<input className="hub-input" aria-label={(zh ? '名称 ' : 'Title ') + number}
                  value={choice.title} disabled={!active || !!current} onChange={e => edit(i, { title: e.target.value })}/></label>
                <label>{zh ? '编号' : 'Code'}<input className="hub-input" aria-label={(zh ? '编号 ' : 'Code ') + number}
                  value={choice.code} disabled={!active || !!current} onChange={e => edit(i, { code: e.target.value })}/></label>
                <label>{zh ? '类别' : 'Category'}<select className="hub-select" aria-label={(zh ? '类别 ' : 'Category ') + number}
                  value={choice.typeId} disabled={!active || !!current} onChange={e => edit(i, { typeId: e.target.value })}>
                  {preview.types.map(type => <option key={type.id} value={type.id}>{type.name}</option>)}</select></label>
                <label>{zh ? '存储方式' : 'Storage'}<select className="hub-select" aria-label={(zh ? '存储方式 ' : 'Storage ') + number}
                  value={choice.storageMode} disabled={!active || !!hasCopy} onChange={e => edit(i, { storageMode: e.target.value as LibraryChoice['storageMode'] })}>
                  <option value="reference">{hasCopy ? (zh ? '仅关联来源' : 'Link source only') : (zh ? '引用' : 'Reference')}</option>
                  <option value="managed_copy">{zh ? '托管副本' : 'Managed copy'}</option>
                </select></label>
              </div>
            </section>
          })}
          {visible.length > perPage && <div className="library-actions">
            <button className="hub-btn" disabled={!page} onClick={() => setPage(page - 1)}>{zh ? '上一页' : 'Previous'}</button>
            {page + 1} / {Math.ceil(visible.length / perPage)}
            <button className="hub-btn" disabled={(page + 1) * perPage >= visible.length} onClick={() => setPage(page + 1)}>{zh ? '下一页' : 'Next'}</button>
          </div>}
        </fieldset>}
        {preview && !expiredPreview && <div className="library-actions">{sourceButtons}</div>}
      </>}
    </div>
    {batch && !receipt && <footer>
      <div className="library-toolbar">
        <strong>{zh ? '已选' : 'Selected'} {batch.items.length} / 100 · {batch.sources.length} {zh ? '个来源' : 'sources'} · {size(batch.bytes)}</strong>
        {batch.managed && <><span title={managed?.name}>{managed?.name}</span>
          <button disabled={locked || expiredPreview || changed} className="hub-btn" onClick={() => void choose('managed')}>
            {zh ? '选择托管目录' : 'Choose managed folder'}</button></>}
      </div>
      {batch.managed && <small>{zh ? '副本写入独立批次目录。托管目录不能与来源相同或互相包含。' :
        'Copies go into a new batch folder. The managed folder must not overlap the source.'}</small>}
      {batch.tooLarge ? <div role="alert">{importError('LIBRARY_LIMIT', zh)}</div>
        : batch.invalid ? <div role="alert">{zh ? '请核对名称、编号或类别' : 'Check title, code or category'} · #{index.get(batch.invalid.rowId)! + 1}</div>
        : projects.length > 100 && <div role="alert">{zh ? '每批最多关联 100 个项目。' : 'Link up to 100 projects per batch.'}</div>}
    </footer>}
  </div>
}
