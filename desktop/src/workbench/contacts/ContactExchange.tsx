import { useLayoutEffect, useRef, useState } from 'react'
import { errorCode } from '../../bridge/errors'
import {
  hubContactsExport, hubContactsExportPreview, hubContactsImport, hubContactsImportPreview, type ExportPreview,
  type ContactFormat, type ImportSource, type ImportPreview,
} from '../../bridge/contacts'
import type { ContactsProps } from './ContactsView'

type Props = { props: ContactsProps; done: (notice?: string) => void }
const MAX_BYTES = 1024 * 1024
function readFile(file: File) {
  return new Promise<string>((resolve, reject) => {
    const reader = new FileReader()
    reader.onload = () => {
      try {
        // 保留原 BOM 和换行。确认时与预览使用完全相同的文本。
        resolve(new TextDecoder('utf-8', { fatal: true, ignoreBOM: true }).decode(reader.result as ArrayBuffer))
      } catch (err) { reject(err) }
    }
    reader.onerror = reader.onabort = () => reject(new Error())
    reader.readAsArrayBuffer(file)
  })
}

function useExchange({ state, stale, expired }: ContactsProps) {
  const ticket = useRef(0)
  const [loading, setLoading] = useState(false)
  const [failed, setFailed] = useState(false)
  useLayoutEffect(() => {
    setLoading(false)
    setFailed(false)
    return () => { ticket.current++ }
  }, [state.revision])
  const request = async (job: (live: () => boolean) => Promise<void>) => {
    const id = ++ticket.current
    const live = () => id === ticket.current
    setLoading(true)
    setFailed(false)
    try { await job(live) }
    catch (err) {
      if (!live()) return
      setFailed(true)
      if (errorCode(err) === 'STALE_SESSION') expired()
      if (errorCode(err) === 'STALE_REVISION') stale()
    } finally {
      if (live()) setLoading(false)
    }
  }
  return { loading, failed, request }
}

export function ContactImport({ props, done }: Props) {
  const { zh, state, session, busy, save } = props
  const { loading, failed, request } = useExchange(props)
  const [filename, setFilename] = useState('')
  const [preview, setPreview] = useState<{ source: ImportSource; result: ImportPreview; revision: number }>()
  const [limit, setLimit] = useState(50)
  const current = preview?.revision === state.revision ? preview : undefined
  const choose = (file?: File) => {
    if (!file) return
    setFilename(file.name)
    setPreview(undefined)
    setLimit(50)
    void request(async live => {
      if (file.size > MAX_BYTES || !/\.(csv|vcf|vcard)$/i.test(file.name)) throw new Error()
      const text = await readFile(file)
      if (!live()) return
      const source: ImportSource = { format: /\.csv$/i.test(file.name) ? 'csv' : 'vcard', text }
      const result = await hubContactsImportPreview(session, { spaceId: state.spaceId, expectedRevision: state.revision, ...source })
      if (live()) setPreview({ source, result, revision: state.revision })
    })
  }
  const confirm = async () => {
    if (!current || busy || !current.result.added) return
    const { source, result, revision } = current
    const input = { ...source, previewId: result.previewId }
    if (await save(revision, guard => hubContactsImport(session, input, guard))) {
      done(zh ? '已导入 ' + result.added + ' 人' : 'Imported ' + result.added + ' contacts')
    }
  }
  return <section className="contact-form contact-exchange">
    <div className="contact-row">
      <label className="hub-btn contact-file-picker">{zh ? '选择通讯录文件' : 'Select contact file'}
        <input type="file" disabled={busy} accept=".csv,.vcf,.vcard" aria-describedby="contact-import-name"
          onChange={e => { choose(e.target.files?.[0]); e.target.value = '' }} />
      </label>
      <span id="contact-import-name">{filename}</span>
    </div>
    <p>{zh ? 'UTF-8 CSV 或 vCard，最大 1 MiB、2,000 人。CSV 表头需包含 name，单位列用 org。'
      : 'UTF-8 CSV or vCard, up to 1 MiB and 2,000 people. CSV requires name. Use org for organization.'}</p>
    {loading && <p role="status">{zh ? '核对中…' : 'Checking…'}</p>}
    {failed && <p role="alert">{zh ? '预览失败，请检查格式、编码和人数。' : 'Check file format, encoding and row count.'}</p>}
    {preview && !current && <p role="alert">{zh ? '通讯录已变化，请重新选择文件。' : 'Contacts changed. Select the file again.'}</p>}
    {current && <>
      <strong>{zh ? '新增 ' + current.result.added + ' 人，同姓名同单位跳过 ' + current.result.duplicates + ' 人'
        : current.result.added + ' new, ' + current.result.duplicates + ' duplicate names in the same organization skipped'}</strong>
      <div className="contact-import-rows">
        {current.result.rows.slice(0, limit).map((row, i) => <div key={i}>
          <strong>{row.name}</strong><span>{[row.org, row.title, row.group, ...row.tags].filter(Boolean).join(' · ')}</span>
          <span>{row.duplicate ? (zh ? '重复跳过' : 'Skip duplicate') : (zh ? '新增' : 'New')}</span>
        </div>)}
        {limit < current.result.rows.length && <button type="button" className="hub-btn" onClick={() => setLimit(limit + 50)}>
          {zh ? '显示更多' : 'Show more'}</button>}
      </div>
    </>}
    <footer className="hub-topbar-actions">
      {current && <button type="button" className="hub-btn hub-btn--primary" disabled={busy || !current.result.added}
        onClick={() => void confirm()}>{zh ? '确认导入 ' + current.result.added + ' 人' : 'Import ' + current.result.added + ' contacts'}</button>}
      <button type="button" className="hub-btn" disabled={busy} onClick={() => done()}>{zh ? '取消' : 'Cancel'}</button>
    </footer>
  </section>
}

export function ContactExport({ props, done }: Props) {
  const { zh, state, session, busy } = props
  const { loading, failed, request } = useExchange(props)
  const [format, setFormat] = useState<ContactFormat>('csv')
  const [includePrivate, setIncludePrivate] = useState(false)
  const [preview, setPreview] = useState<ExportPreview>()
  const [incomplete, setIncomplete] = useState(false)
  const query = { spaceId: state.spaceId, expectedRevision: state.revision, format, includePrivate }
  const inspect = () => {
    setIncomplete(false)
    void request(async live => {
      const next = await hubContactsExportPreview(session, query)
      if (next.count !== state.contacts.length) throw { code: 'STALE_REVISION' }
      if (live()) setPreview(next)
    })
  }
  const submit = () => {
    if (!preview || busy || loading) return
    setIncludePrivate(false)
    setPreview(undefined)
    void request(async live => {
      try {
        const result = await hubContactsExport(session, { ...query, previewId: preview.previewId })
        if (result && live()) done(zh ? '已导出 ' + result.count + ' 人' : 'Exported ' + result.count + ' contacts')
      } catch (err) {
        if (live()) setIncomplete(errorCode(err) === 'CONTACT_EXPORT_INCOMPLETE')
        throw err
      }
    })
  }
  return <section className="contact-form contact-exchange">
    <h2>{zh ? '当前空间 · ' + state.contacts.length + ' 人' : state.contacts.length + ' contacts in this space'}</h2>
    <label>{zh ? '导出格式' : 'Export format'}
      <select className="hub-select" value={format} disabled={loading}
        onChange={e => { setPreview(undefined); setIncludePrivate(false); setFormat(e.target.value as ContactFormat) }}>
        <option value="csv">CSV</option><option value="vcard">vCard</option>
      </select>
    </label>
    <p>{zh ? '默认仅导出姓名、单位、职位和分组。' : 'By default, only names, organizations, positions and groups are included.'}</p>
    <label className="contact-consent"><input type="checkbox" checked={includePrivate} disabled={loading}
      onChange={e => { setPreview(undefined); setIncludePrivate(e.target.checked) }} />
      {zh ? '另含电话、邮箱、微信、标签和自定义属性' : 'Also include phone, email, WeChat, tags and custom fields'}
    </label>
    {loading && <p role="status">{zh ? '处理中…' : 'Working…'}</p>}
    {failed && <p role="alert">{incomplete
      ? (zh ? '导出未完成，目标位置可能残留文件，请核查后再试。' : 'Export incomplete. Check the destination for a partial file before retrying.')
      : (zh ? '导出失败，请检查权限并重新预览。' : 'Check access and preview the export again.')}</p>}
    {preview && <>
      <strong>{zh ? '导出清单 · ' + preview.count + ' 人' : 'Export list · ' + preview.count + ' contacts'}</strong>
      <p>{zh ? '请核对下方完整内容。手填字段仍可能含联系方式、路径或其他敏感信息。'
        : 'Check all entries below. Free text may still contain contact details, paths or other sensitive information.'}</p>
      <pre className="contact-export-preview" tabIndex={0} aria-label={zh ? '导出内容' : 'Export contents'}>{preview.text}</pre>
    </>}
    <footer className="hub-topbar-actions">
      {preview ? <button type="button" className="hub-btn hub-btn--primary" disabled={busy || loading}
        onClick={submit}>{zh ? '另存到本机' : 'Save as'}</button>
        : <button type="button" className="hub-btn hub-btn--primary" disabled={busy || loading || !state.contacts.length}
          onClick={inspect}>{zh ? '预览导出' : 'Preview export'}</button>}
      <button type="button" className="hub-btn" disabled={loading} onClick={() => done()}>{zh ? '取消' : 'Cancel'}</button>
    </footer>
  </section>
}
