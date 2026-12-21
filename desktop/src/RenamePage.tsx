import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { ArrowLeft, File, RefreshCw, Undo2 } from 'lucide-react'
import { readFileReview, type FileReviewItem } from './bridge/fileReview'
import { renameSession, type RenameHistory, type RenamePlan } from './bridge/rename'
import { errorCode } from './bridge/errors'
import './styles/rename.css'

const words = {
  zh:{
    previewOnly:'当前系统仅供预演，原件不会改名。',impact:(groups:number,finals:number)=>`1 份文件 · ${groups} 个版本组 · ${finals} 个定稿`,
    unknown:'无法核实版本组引用。',links:'外部链接可能失效。',undoHint:'可从操作记录预演撤销。',reverse:'撤销会新增一条操作记录。',
    title:'文件改名',back:'返回目录',discard:'放弃并返回',reload:'重新核对',busy:'正在核对…',
    original:'原文件',search:'搜索文件名或路径',next:'下一页',prev:'上一页',none:'没有可改名的文件',
    name:'新文件名',preview:'预演改名',choose:'选择一个文件',confirm:'确认改名',cancel:'取消',
    changes:'文件操作记录',empty:'暂无操作记录',undo:'预演撤销',restore:'预演恢复',undoConfirm:'确认撤销',to:'改为',
    limited:'请先返回工作台，在工作空间中选择「完整管理」，再重新打开文件夹。',
    readonly:'当前项目或存储位置不允许改名。',invalid:'请输入有效的单个文件名。',tooLarge:'当前仅支持 64 MiB 以内的文件。',
    changed:'文件或项目已变化，请重新核对。',failed:'无法完成操作，请核对原件和操作记录。',collision:'目标已存在，未覆盖。请重新核对。',
    applied:'改名完成',appliedWithSnapshot:'改名完成（已自动创建受保护快照留底）',undone:'已撤销',completed:'已完成',pending:'待核实',intermediate:'待恢复',conflict:'位置冲突',
    caseOnly:'仅更改大小写',temporary:'临时位置',undoEntry:'撤销记录',space:'可用空间不足。',noExtension:'文件扩展名将改变',
    preSnapshotNote:'执行改名前将自动为原件创建一条受保护的 C04 内容快照留底（与原件内容逐字节校验）。',
    apfsRiskNote:'macOS APFS 无法在改名瞬间原子阻断其他应用并发替换源文件；请确认当前没有外部程序正在写入此文件。',
    apfsRiskAck:'我已了解 macOS APFS 并发替换边界，确认先创建受保护快照再执行原件改名',
    apfsUndoAck:'我已了解 macOS APFS 并发替换边界，确认执行原件撤销改名',
    snapshotBadge:'已留底受保护快照',
  },
  en:{
    previewOnly:'Preview only on this system. No files will be renamed.',impact:(groups:number,finals:number)=>`Files 1 · Version groups ${groups} · Finals ${finals}`,
    unknown:'Could not verify version references.',links:'External links may break.',undoHint:'Preview undo in File operations.',reverse:'Undo adds an entry to File operations.',
    title:'Rename files',back:'Back to catalog',discard:'Discard and go back',reload:'Check again',busy:'Checking…',
    original:'Original file',search:'Search by name or path',next:'Next page',prev:'Previous page',none:'No eligible files',
    name:'New file name',preview:'Preview rename',choose:'Select a file',confirm:'Confirm rename',cancel:'Cancel',
    changes:'File operations',empty:'No operations yet',undo:'Preview undo',restore:'Preview recovery',undoConfirm:'Confirm undo',to:'Change to',
    limited:'Return to the workspace menu, select Full management and reopen this folder.',
    readonly:'This project or location does not allow renaming.',invalid:'Enter one valid file name.',tooLarge:'Files must be 64 MiB or smaller.',
    changed:'The files or project changed. Check again.',failed:'Check the original file and operation history.',collision:'The destination exists. Nothing was overwritten.',
    applied:'Renamed',appliedWithSnapshot:'Renamed (protected C04 snapshot saved)',undone:'Undone',completed:'Completed',pending:'Check required',intermediate:'Recovery needed',conflict:'Location conflict',
    caseOnly:'Case-only change',temporary:'Intermediate name',undoEntry:'Undo',space:'Not enough storage.',noExtension:'The file extension will change',
    preSnapshotNote:'A protected C04 snapshot of the original bytes will be captured and verified automatically before renaming.',
    apfsRiskNote:'macOS APFS cannot atomically prevent another app from replacing the source file at the exact rename instant; ensure no other app is modifying this file.',
    apfsRiskAck:'I understand the macOS APFS concurrent-replacement boundary and confirm creating a protected snapshot before renaming',
    apfsUndoAck:'I understand the macOS APFS concurrent-replacement boundary and confirm undoing this rename',
    snapshotBadge:'Protected snapshot saved',
  },
}
type Props={session:string,cursor:string,tabId?:string,layoutKey?:string,manage:boolean,language:keyof typeof words,
  onBusy:(v:boolean)=>void,onDirty:(v:boolean)=>void,onClose:()=>void,onExpired:()=>void,onChanged:()=>void}
type Issue='changed'|'invalid'|'collision'|'readonly'|'tooLarge'|'failed'|'space'
function reason(code:unknown):Issue {
  switch(code){
    case 'INVALID_NAME':return 'invalid'
    case 'ALREADY_EXISTS':case 'TARGET_EXISTS':return 'collision'
    case 'COMPARE_LIMIT':case 'SNAPSHOT_LIMIT':return 'tooLarge'
    case 'READ_ONLY':case 'ACCESS_DENIED':return 'readonly'
    case 'INSUFFICIENT_SPACE':return 'space'
    case 'STALE_PAGE':case 'STORAGE_CHANGED':case 'IDENTITY_CHANGED':case 'STALE_REVISION':return 'changed'
    default:return 'failed'
  }
}
const extension=(name:string)=>name.lastIndexOf('.')>0?name.slice(name.lastIndexOf('.')).toLowerCase():''
const size=80
export function RenamePage(props:Props){
  return <RenameEditor key={JSON.stringify([props.session,props.cursor])} {...props}/>
}
function RenameEditor({session,cursor,tabId,layoutKey,manage,language,onBusy,onDirty,onClose,onExpired,onChanged}:Props){
  const t=words[language]
  const [files,setFiles]=useState<FileReviewItem[]>([])
  const [history,setHistory]=useState<RenameHistory>()
  const [query,setQuery]=useState('')
  const [page,setPage]=useState(0)
  const [source,setSource]=useState<FileReviewItem>()
  const [name,setName]=useState('')
  const [plan,setPlan]=useState<RenamePlan>()
  const [riskAck,setRiskAck]=useState(false)
  const [busy,setBusy]=useState(false)
  const [issue,setIssue]=useState<Issue>()
  const [done,setDone]=useState<'applied'|'appliedWithSnapshot'|'undone'>()
  const epoch=useRef(0)
  const pending=useRef(false)
  const composing=useRef(false)
  const api=useMemo(()=>renameSession(session,cursor),[session,cursor])
  const dirty=!!plan||!!source&&name!==source.path.at(-1)
  const enabled=manage&&history?.canRename
  const visible=useMemo(()=>files.filter(f=>f.path.join('/').toLowerCase().includes(query.trim().toLowerCase())),[files,query])
  const reload=useCallback(async()=>{
    const now=++epoch.current
    setHistory(undefined);setFiles([]);setSource(undefined);setPage(0);setPlan(undefined);setRiskAck(false);setIssue(undefined)
    try{
      const result=await api.history()
      if(epoch.current!==now)return
      const view=manage&&result.canRename?await readFileReview(session,cursor):undefined
      if(epoch.current!==now)return
      setFiles(view?.items.filter(f=>f.available&&f.state==='present'&&f.kind==='file')??[])
      setHistory(result)
    }catch(error){
      if(epoch.current!==now)return
      if(errorCode(error)==='STALE_SESSION')onExpired()
      else setIssue(reason(errorCode(error)))
    }
  },[session,cursor,api,manage,onExpired])
  useEffect(()=>{
    void reload()
    function changed(event:Event){
      const change=(event as CustomEvent).detail
      if(!change||tabId&&change.tabId===tabId||layoutKey&&change.layoutKey&&change.layoutKey!==layoutKey)return
      if(!['project','rules','sharing','metadata'].includes(change.kind))return
      epoch.current++
      setHistory(undefined);setSource(undefined);setPlan(undefined);setRiskAck(false);setFiles([]);setDone(undefined);setIssue('changed')
    }
    window.addEventListener('folderweave-change',changed)
    return ()=>{epoch.current++;window.removeEventListener('folderweave-change',changed)}
  },[reload,tabId,layoutKey])
  useEffect(()=>{onDirty(dirty)},[dirty,onDirty])

  async function act(preview?:()=>Promise<RenamePlan>){
    if(pending.current||!manage||(!preview&&(!plan?.executionSupported||(plan.requiresRiskAck&&!riskAck))))return
    const now=++epoch.current
    pending.current=true;setBusy(true);onBusy(true);setIssue(undefined);setDone(undefined)
    try{
      if(preview){
        const value=await preview()
        if(now===epoch.current){setPlan(value);setRiskAck(false)}
      }else if(plan){
        const result=await api.execute(plan.token,riskAck)
        if(now!==epoch.current)return
        onChanged()
        await reload()
        if(result.state==='completed')setDone(plan.undoOf?'undone':result.preSnapshotId?'appliedWithSnapshot':'applied')
        else setIssue('changed')
      }
    }catch(error){
      if(now!==epoch.current)return
      const code=errorCode(error)
      if(code==='STALE_SESSION'){onExpired();return}
      if(!preview){onChanged();await reload()}
      setIssue(reason(code));setPlan(undefined);setRiskAck(false)
    }finally{
      pending.current=false;setBusy(false);onBusy(false)
    }
  }
  function clear(){composing.current=false;setSource(undefined);setPlan(undefined);setRiskAck(false);setName('');setIssue(undefined);setDone(undefined)}
  return <section className="catalog-view rename-page" aria-label={t.title}>
    <div className="catalog-head">
      <button autoFocus disabled={busy} onClick={()=>{onDirty(false);onClose()}}><ArrowLeft/>{dirty?t.discard:t.back}</button>
      <h1>{t.title}</h1>
      <button disabled={busy||dirty} onClick={()=>{setDone(undefined);void reload()}}><RefreshCw/>{t.reload}</button>
    </div>
    {issue?<div role="alert" className="catalog-message">{t[issue]}</div>:done&&<div role="status" className="catalog-message">{t[done]}</div>}
    {!history&&!issue&&<div className="catalog-message" role="status">{t.busy}</div>}
    {history&&<div className="rename-content">
      <div className="rename-chooser">
        <h2>{t.original}</h2>
        {!enabled?<p>{manage?t.readonly:t.limited}</p>:<>
          <input type="search" value={query} aria-label={t.search} placeholder={t.search} disabled={busy||dirty}
            onChange={e=>{setQuery(e.target.value);setPage(0)}}/>
          <div className="rename-files">
            {!visible.length&&<p>{t.none}</p>}
            {visible.slice(page*size,(page+1)*size).map(file=><button key={file.id} aria-pressed={source?.id===file.id}
              disabled={busy||dirty} onClick={()=>{clear();setSource(file);setName(file.path.at(-1)??'')}}><File/><span>{file.path.join(' / ')}</span></button>)}
          </div>
          {visible.length>size&&<div className="catalog-pager">
            <button disabled={busy||dirty||page===0} onClick={()=>setPage(page-1)}>{t.prev}</button>
            <span>{page+1} / {Math.ceil(visible.length/size)}</span>
            <button disabled={busy||dirty||(page+1)*size>=visible.length} onClick={()=>setPage(page+1)}>{t.next}</button>
          </div>}
        </>}
      </div>
      <div className="rename-work">
        {plan?<div className="rename-confirm">
          <h2>{!plan.executionSupported?t.preview:plan.undoOf?t.undoConfirm:t.confirm}</h2>
          <dl><dt>{t.original}</dt><dd>{plan.from.join(' / ')}</dd><dt>{t.to}</dt><dd>{plan.to.join(' / ')}</dd></dl>
          <p>{plan.impact?t.impact(plan.impact.versionGroups,plan.impact.finalGroups):t.unknown}</p>
          <p>{plan.executionSupported?t.links+" "+(plan.undoOf?t.reverse:t.undoHint):t.previewOnly}</p>
          {plan.caseOnly&&<p>{t.caseOnly}</p>}
          {extension(plan.from.at(-1)??'')!==extension(plan.to.at(-1)??'')&&<p>{t.noExtension}</p>}
          {plan.executionSupported&&(plan.preSnapshotRequired||plan.requiresRiskAck)&&<div className="rename-risk-box">
            {plan.preSnapshotRequired&&<p>{t.preSnapshotNote}</p>}
            {plan.requiresRiskAck&&<>
              <p className="rename-risk-warn">{t.apfsRiskNote}</p>
              <label className="rename-risk-ack">
                <input type="checkbox" checked={riskAck} disabled={busy} onChange={e=>setRiskAck(e.target.checked)}/>
                <span>{plan.undoOf?t.apfsUndoAck:t.apfsRiskAck}</span>
              </label>
            </>}
          </div>}
          <div className="rename-actions"><button autoFocus disabled={busy} onClick={clear}>{t.cancel}</button>
            {plan.executionSupported&&<button className="primary" disabled={busy||(!!plan.requiresRiskAck&&!riskAck)} onClick={()=>void act()}>{plan.undoOf?t.undoConfirm:t.confirm}</button>}</div>
        </div>:enabled&&source?<form key={source.id} onSubmit={e=>{e.preventDefault();if(!composing.current&&name.trim()&&dirty)void act(()=>api.preview(source.id,name))}}>
          <p>{source.path.join(' / ')}</p>
          <label>{t.name}<input autoFocus value={name} onCompositionStart={()=>{composing.current=true}}
            onCompositionEnd={()=>{composing.current=false}} onBlur={()=>{composing.current=false}} disabled={busy} onChange={e=>{setName(e.target.value);setIssue(undefined)}}/></label>
          <div className="rename-actions"><button type="button" disabled={busy} onClick={clear}>{t.cancel}</button>
            <button className="primary" disabled={busy||!dirty||!name.trim()}>{t.preview}</button></div>
        </form>:enabled&&<p>{t.choose}</p>}
        <section className="rename-history"><h2>{t.changes}</h2>
          {!history.operations.length&&<p>{t.empty}</p>}
          {history.operations.map(row=><article key={row.id}>
            <div><small>{row.undoOf?t.undoEntry+' · ':''}{t[row.state]}</small>
              <div>{row.from.join(' / ')} → {row.to.join(' / ')}</div>
              {row.preSnapshotId&&<small>{t.snapshotBadge}</small>}
              {row.intermediate&&<small>{t.temporary} · {row.intermediate}</small>}</div>
            {manage&&row.canUndo&&<button disabled={busy||dirty} onClick={()=>{setSource(undefined);void act(()=>api.undo(row.id))}}>
              <Undo2/>{row.state==='completed'?t.undo:t.restore}</button>}
          </article>)}
        </section>
      </div>
    </div>}
  </section>
}
