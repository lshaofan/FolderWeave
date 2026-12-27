import { useContext, useLayoutEffect, useState } from 'react'
import {
  accessMarkdownDocument, chooseMarkdownDirectory, saveReadingCopy,
  type ExternalNote as Note, type MarkdownDirectory as Directory, type ReadingFormat,
} from '../../bridge/hubKnowledge'
import { errorCode } from '../../bridge/errors'
import { KnowledgeClose } from './useKnowledgeClose'
import './exchange.css'

type Props = {
  session: string; spaceId: string; revision: number; canEdit: boolean; pages: ReadonlyArray<{ id: string; title: string; content: string }>; zh: boolean
  back: () => void; migration?: () => void
}
export function KnowledgeExchange({session, spaceId, revision, canEdit, pages, zh, back, migration}: Props) {
  const t = (a:string,b:string) => zh ? a : b
  const [pageIds, setPageIds] = useState<string[]>([])
  const [attachments, setAttachments] = useState(false)
  useLayoutEffect(() => { setPageIds([]); setAttachments(false) }, [revision])
  const [format,setFormat] = useState<ReadingFormat>('bundle')
  const [directory,setDirectory] = useState<Directory>()
  const [note,setNote] = useState<Note>()
  const [editing,setEditing] = useState(false)
  const [content,setContent] = useState('')
  const [busy,setBusy] = useState(false)
  const [message,setMessage] = useState('')
  const dirty = !!note && note.content !== content
  const {attach,onDirty} = useContext(KnowledgeClose)
  useLayoutEffect(() => {
    onDirty?.(dirty || busy)
    return () => onDirty?.(false)
  }, [dirty,busy,onDirty])
  useLayoutEffect(() => attach(async () => busy ? 'reading' : dirty ? 'editing' : 'ready'), [attach,busy,dirty])
  async function run(action:()=>Promise<void>) {
    if (busy) return
    setBusy(true)
    setMessage('')
    try { await action() } catch(e) {
      setMessage(errorCode(e)==='MARKDOWN_CONFLICT'
        ? t('磁盘内容已变化，保留了你的编辑。请复制后重新读取。','File changed. Copy your edits before reloading.')
        : t('操作未完成。请检查授权、文件大小或另选空闲文件名。','Check access and file size or choose an unused name.'))
    } finally { setBusy(false) }
  }
  function read(index:number, save?:string) {
    if (!directory || index < 0) return
    void run(async () => {
      const result = await accessMarkdownDocument(session, {
        token:directory.token,index,edit:editing && canEdit,save,baseline:note?.baselineSha256,
      })
      setNote(result)
      setContent(result.content)
      setEditing(false)
      if (save!==undefined) setMessage(t('已保存，恢复只读。','Saved. Read-only again.'))
    })
  }
  return <section className="kb-exchange" data-search-dirty={dirty || undefined} data-knowledge-reading={dirty || busy || undefined} aria-busy={busy}>
    <header><button autoFocus type="button" className="hub-btn" disabled={dirty || busy} onClick={back}>{t('返回知识库','Back to knowledge')}</button>
      <h1 className="hub-title">{t('导出与外部笔记','Export and external notes')}</h1></header>
    <p role="status">{busy ? t('处理中…','Working…') : message}</p>
    {!note && <>
      <h2>{t('阅读副本','Reading copy')} · {pageIds.length} / {pages.length}</h2>
      <fieldset disabled={busy} className="kb-copy-scope">
        <legend>{t('仅导出勾选的页面，请排除私密内容','Choose pages to export. Exclude private content.')}</legend>
        {pages.map((page, i) => <label key={page.id}>
          <input type="checkbox" checked={pageIds.includes(page.id)}
            onChange={event => setPageIds(event.target.checked ? [...pageIds, page.id] : pageIds.filter(id => id !== page.id))} />
          {i+1}. {page.title} · {page.content.slice(0,64)}
        </label>)}
      </fieldset>
      {format === 'bundle' && <label><input type="checkbox" checked={attachments} disabled={busy}
        onChange={event => setAttachments(event.target.checked)} />
        {t('包含所选页面的全部附件','Include all attachments of selected pages')}</label>}
      <p>{format==='bundle' ? t('ZIP 保留所选页面之间的上级链接和引用。','ZIP preserves links and parent relationships among selected pages.')
        : t('仅导出标题和正文，省略层级、链接目标、附件与交互控件。','Titles and plain text only. No hierarchy, link targets, attachments or interactive controls.')}</p>
      <p>{t('不含草稿、回收站和历史版本。正文不会自动脱敏，格式可能变化。','No drafts, trash or history. Formatting may change. Text is not redacted.')}</p>
      <select className="hub-select" aria-label={t('副本格式','Copy format')} value={format} disabled={busy} onChange={e=>setFormat(e.target.value as ReadingFormat)}>
        <option value="bundle">Markdown + ZIP</option><option value="html">HTML</option>
        <option value="pdf">PDF</option><option value="docx">DOCX</option>
      </select>
      <button className="hub-btn hub-btn--primary" disabled={!pageIds.length || busy} onClick={()=>void run(async()=>{
        const saved=await saveReadingCopy(session, {spaceId,expectedRevision:revision,format,pageIds,includeAttachments:format === 'bundle' && attachments})
        setMessage(saved ? t('已导出 ','Saved ')+saved.fileName : t('已取消','Cancelled'))
      })}>{t('另存副本','Save copy')}</button>
      <h2>{t('可恢复的数据包','Restorable package')}</h2>
      <p>{t('迁移整个工作空间时，在导入 / 导出里选择附件和历史版本。','For workspace migration, choose attachments and history in Import / Export.')}</p>
      {migration && <button disabled={busy} className="hub-btn" onClick={migration}>{t('迁移工作空间','Migrate workspace')}</button>}
    </>}
    <h2>{t('外部 Markdown 目录','External Markdown folder')}</h2>
    {!note && <button className="hub-btn" disabled={busy} onClick={()=>void run(async()=>{
      const result=await chooseMarkdownDirectory(session)
      if (result) setDirectory(result)
    })}>{t('只读打开目录','Open read-only')}</button>}
    {directory && (directory.files.length ? <select className="hub-select" disabled={busy || dirty} aria-label={t('笔记文件','Note file')}
      value={note ? directory.files.indexOf(note.relativePath) : -1} onChange={e=>read(Number(e.target.value))}>
      <option value={-1} disabled>{t('选择笔记','Choose note')}</option>
      {directory.files.map((name,index)=><option key={name} value={index}>{name}</option>)}</select> : <p>{t('没有可读的 Markdown 文件','No readable Markdown files')}</p>)}
    {directory && note && <>
      <textarea className="hub-input" aria-label={t('外部笔记正文','External note')} readOnly={busy || !canEdit || !editing}
        value={content} onChange={e=>setContent(e.target.value)} />
      {editing && <p>{t('保存保留「原名.编号.bak」。若中断后原件缺失，请把该备份复制回原名，并检查同编号的 .pending 编辑稿。','Saving keeps original-name.id.bak. If interrupted and the original is missing, copy the backup to its original name and check the matching .pending draft.')}</p>}
      {canEdit && (!editing ? <button className="hub-btn" disabled={busy} onClick={()=>setEditing(true)}>{t('启用本次编辑','Enable editing once')}</button>
        : <button className="hub-btn hub-btn--primary" disabled={busy || !dirty || !content} onClick={()=>read(directory.files.indexOf(note.relativePath),content)}>{t('保存到原文件','Save to original')}</button>)}
      <button className="hub-btn" disabled={busy} onClick={()=>{
        if (dirty && !confirm(t('放弃本次编辑？','Discard changes?'))) return
        setNote(undefined);setEditing(false);setContent('');setMessage('')
      }}>{t('关闭笔记','Close note')}</button>
    </>}
  </section>
}
