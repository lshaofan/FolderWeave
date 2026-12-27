import { useLayoutEffect, useRef, useState } from 'react'
import type { HubResolvedTarget } from '../../bridge/hub'
import { endpoint, previewDelivery, resolveDestination, type Preview } from '../../bridge/hubDelivery'
import { errorCode } from '../../bridge/errors'
import { useDeliveryFocus } from './focus'
import { explain } from './messages'
import type { Props } from './ProjectDelivery'
import { deliveryPath, resolveSelection, type DeliveryStart } from './sources'

const revoked = new Set(['STALE_REVISION','STALE_SESSION','ACCESS_DENIED','UNBOUND','NOT_FOUND','AMBIGUOUS',
  'IDENTITY_CHANGED','SOURCE_CHANGED','VOLUME_OFFLINE','ROOTS_REVOKED','RESCAN_REQUIRED','READ_ONLY'])
type Draft = {recipient:string; purpose:string; notes:string; outputName:string; mode:'zip'|'folder'}
type Review = {plan:Preview; destination:HubResolvedTarget; exclude:string[]}
type FormProps = Props & {start:DeliveryStart; done:(id:string)=>void}
export function DeliveryForm(props:FormProps) {
  const {session,start,state,project,epoch,zh,blocked,readOnly,busy,publish,onExpired,done} = props
  const {scope} = start
  const display = deliveryPath(state)
  const folders = project.folders.filter(f=>f.status==='available')
  const [draft,edit] = useState<Draft>({recipient:'',purpose:'',notes:'',outputName:'',mode:'zip'})
  const [folder,setFolder] = useState('')
  const [path,setPath] = useState('')
  const [items,setItems] = useState<HubResolvedTarget[]>()
  const [selected,select] = useState(new Set<string>())
  const [review,setReview] = useState<Review>()
  const [interruption,setInterruption] = useState<{destination:HubResolvedTarget;outputName:string}>()
  const [ack,agree] = useState(false)
  const [waiting,wait] = useState(false)
  const [fault,setFault] = useState('')
  const [expired,expire] = useState(false)
  const ticket = useRef(0)
  const pending = useRef(false)
  const panel = useDeliveryFocus(review,fault)
  const active = !expired && !blocked && !readOnly && epoch===start.epoch && scope.expectedRevision===state.revision &&
    scope.spaceId===state.spaceId && scope.projectId===project.id && start.inputs.every(i=>folders.some(f=>f.id===i.folderId))
  const locked = busy || waiting || !!interruption
  const chosen = items?.filter(i=>selected.has(i.stableId)) ?? []
  const ready = active && !locked && !!chosen.length && !!folder && [draft.recipient,draft.purpose,draft.outputName].every(s=>s.trim())
  function fail(err:unknown) {
    const code = errorCode(err)
    setFault(explain(code,zh))
    if (revoked.has(String(code))) expire(true)
    if (code==='STALE_SESSION') onExpired()
  }
  useLayoutEffect(()=>{
    const token = ++ticket.current
    if (!active) {
      setItems(undefined); setReview(undefined); setInterruption(undefined); setFolder(''); setPath(''); select(new Set())
      return
    }
    void resolveSelection(session,start,()=>token===ticket.current).then(result=>{
      if (token!==ticket.current) return
      setItems(result.items)
      select(result.selected)
    },err=>{ if (token===ticket.current) fail(err) })
    return ()=>{ ticket.current++ }
  },[session,start,active])
  async function inspect(exclude:string[]=[]) {
    if (!ready || pending.current) return
    pending.current=true
    const token = ++ticket.current
    wait(true); setFault(''); agree(false)
    try {
      const destination = review?.destination ?? await resolveDestination(session,scope,folder,path)
      if (token!==ticket.current) return
      const plan = await previewDelivery(session,{...scope,...draft,...(start.baseline && {baseline:start.baseline}),selection:chosen.map(endpoint),destination:endpoint(destination),exclude},chosen)
      if (token===ticket.current) setReview({plan,destination,exclude})
    } catch (err) {
      if (token===ticket.current) {setReview(undefined);fail(err)}
    } finally {
      pending.current=false
      if (token===ticket.current) wait(false)
    }
  }
  async function confirm() {
    if (!ready || pending.current || !review?.plan.canApply || (review.plan.risks.length && !ack)) return
    const token = ++ticket.current
    pending.current=true
    wait(true); setFault('')
    try {
      await publish(review.plan.previewId,ack,{spaceId:scope.spaceId,expectedRevision:scope.expectedRevision,operationId:crypto.randomUUID()},
        ()=>{if (token===ticket.current) done(review.plan.previewId)})
    } catch (err) {
      if (token!==ticket.current) return
      const code = errorCode(err)
      if (code==='DELIVERY_STAGING_REMAINS' || code==='DELIVERY_OUTPUT_UNRECORDED') {
        // 仅保留已核对的原目标及包名，不读取异常消息，不复用这次确认。
        setInterruption({destination:review.destination,outputName:review.plan.outputName})
      }
      setReview(undefined); agree(false); fail(err)
    } finally {
      pending.current=false
      if (token===ticket.current) wait(false)
    }
  }
  const field = (key:Exclude<keyof Draft,'mode'>,label:string) =>
    <label>{label}<input className="hub-input" type="text" required={key!=='notes'} disabled={active && (busy || waiting)}
      readOnly={!active || !!interruption} value={draft[key]} maxLength={key==='notes'?2048:key==='outputName'?240:128}
      onChange={e=>edit({...draft,[key]:e.target.value})}/></label>
  return <section className="delivery-body" data-search-dirty="true" ref={panel} tabIndex={-1}>
    {fault && <div role="alert" className="delivery-text">
      {fault}
      {active && interruption && display(interruption.destination) && <>
        <strong><bdi>{display(interruption.destination)}/{interruption.outputName}</bdi></strong>
        <span>{zh?'如目录已移动，请核对原目录的实际位置。':'If the folder moved, check the original folder at its new location.'}</span>
      </>}
    </div>}
    {!active && !fault && <div role="alert">{zh?'选区或权限已变化，请返回项目重新选择。':'Selection or access changed. Return to the project and select again.'}</div>}
    {active && review ? <>
      <div className="delivery-inline">
        <button className="hub-btn" disabled={locked} onClick={()=>{setReview(undefined);agree(false)}}>{zh?'返回修改':'Back to edit'}</button>
        <h2>{zh?'核对交付清单':'Review delivery'} · {review.plan.items.length}</h2>
        {review.exclude.length>0 && <button className="hub-btn" disabled={locked} onClick={()=>void inspect()}>
          {zh?'恢复全部排除项':'Restore excluded items'} ({review.exclude.length})</button>}
      </div>
      <div className="delivery-text">
        <strong>{display(review.destination)}/{review.plan.outputName}</strong>
        <span>{draft.recipient} · {draft.purpose} · {draft.mode==='zip'?'ZIP':zh?'文件夹':'Folder'}</span>
        {draft.notes && <small>{draft.notes}</small>}
      </div>
      <p>{zh?'接收对象、用途和说明仅保存在本机记录。仅清理副本名，正文、批注及元数据保持原样，请核对个人与内部信息。':
        'Recipient, purpose and notes stay in local history. Only copy names are cleaned. Review original content, comments and metadata for private information.'}</p>
      <div className="delivery-inline"><small>{zh?'随包生成':'Included'}</small>
        <code>delivery-manifest.json</code><code>SHA256SUMS.txt</code><code>signoff.csv</code>
      </div>
      <DeliveryList review={review} zh={zh} locked={locked} path={(folderId,relPath)=>display({projectId:project.id,folderId,relPath})}
        exclude={ids=>void inspect([...review.exclude,...ids])}/>
      {review.plan.risks.length>0 && <div className="delivery-text">
        {review.plan.risks.map(code=><strong className="delivery-risk" key={code}>{explain(code,zh)}</strong>)}
        {review.plan.canApply && <label><input type="checkbox" checked={ack} disabled={locked} onChange={e=>agree(e.target.checked)}/>
          {zh?'我已核对副本中的残留信息，接受上述风险':'I reviewed the remaining information and accept these risks'}</label>}
      </div>}
      {review.plan.canApply && <div className="delivery-inline">
        <button type="button" className="hub-btn hub-btn--primary" disabled={!ready || (!!review.plan.risks.length && !ack)}
          onClick={()=>void confirm()}>{zh?'确认生成 '+review.plan.items.length+' 项':'Create '+review.plan.items.length+' files'}</button>
        <small>{zh?'仅生成本地副本，不自动发送。':'Local copies only. Nothing will be sent.'}</small>
      </div>}
    </> : <>
      {active && !interruption && <div className="delivery-text">
        <h2>{zh?'交付来源':'Sources'} · {selected.size}/{items?.length ?? start.inputs.length}</h2>
        {!items && !fault && <p>{zh?'正在核实原件…':'Verifying sources…'}</p>}
        {items && items.length>selected.size && <p>{zh?'请核对并勾选本次要交付的文件或目录。':'Verify and select the files or folders for delivery.'}</p>}
        {items?.map(item=><label key={item.stableId} className="delivery-source">
          <input type="checkbox" disabled={locked} checked={selected.has(item.stableId)} onChange={e=>{
            const next = new Set(selected)
            if(e.target.checked) next.add(item.stableId)
            else next.delete(item.stableId)
            select(next)
          }}/>
          <bdi>{display(item)}</bdi>{item.kind==='folder' && <small>{zh?'含子目录':'Including subfolders'}</small>}
        </label>)}
      </div>}
      <div className="delivery-fields">
        {field('recipient',zh?'接收对象':'Recipient')}{field('purpose',zh?'用途':'Purpose')}
        {field('outputName',zh?'交付包名称':'Package name')}
        <label>{zh?'输出格式':'Format'}<select className="hub-select" value={draft.mode} disabled={!active || locked}
          onChange={e=>edit({...draft,mode:e.target.value as Draft['mode']})}>
          <option value="zip">ZIP</option><option value="folder">{zh?'文件夹':'Folder'}</option>
        </select></label>
        {active && !interruption && <>
          <label>{zh?'交付目录':'Destination'}<select className="hub-select" value={folder} disabled={locked}
            onChange={e=>{setFolder(e.target.value);setPath('')}}>
            <option value="">{zh?'选择授权目录':'Choose linked folder'}</option>
            {folders.map(f=><option key={f.id} value={f.id}>{display({projectId:project.id,folderId:f.id,relPath:[]})}</option>)}
          </select></label>
          <label>{zh?'子目录（可选）':'Subfolder (optional)'}<input type="text" value={path} className="hub-input"
            disabled={!folder || locked} placeholder={zh?'已有目录，以 / 分隔':'Existing path with /'} onChange={e=>setPath(e.target.value)}/></label>
        </>}
        {field('notes',zh?'说明（可选）':'Notes (optional)')}
      </div>
      {active && !interruption && <div className="delivery-inline">
        <button className="hub-btn hub-btn--primary" disabled={!ready} onClick={()=>void inspect()}>{zh?'预检交付':'Run preflight'}</button>
        <small>{explain('DELIVERY_LIMIT',zh)}</small>
      </div>}
    </>}
    {waiting && active && <p role="status">{zh?'正在核对，请稍候…':'Checking…'}</p>}
  </section>
}

function DeliveryList({review:{plan},zh,locked,path,exclude}:{
  review:Review; zh:boolean; locked:boolean; path:(id:string,path:string[])=>string|undefined; exclude:(ids:string[])=>void
}) {
  const blocked=plan.items.filter(i=>i.blockedReason)
  return <>
    {!!blocked.length && <div className="delivery-inline">
      <strong className="delivery-risk">{zh?'存在阻断项，暂不能生成。':'Resolve blocked items before creating the package.'}</strong>
      <button className="hub-btn" disabled={locked} onClick={()=>exclude(blocked.map(i=>i.stableId))}>
        {zh?'排除全部阻断项':'Exclude all blocked'}</button>
    </div>}
    {!plan.items.length && <p>{zh?'没有可交付文件，请调整来源或恢复排除项。':'No files. Adjust sources or restore exclusions.'}</p>}
    {plan.items.map((item,i)=><div key={item.stableId} className="delivery-row">
      <div className="delivery-text">
        <span>{item.relPath ? path(item.folderId,item.relPath) : (zh?'已隐藏来源 ':'Hidden source ')+(i+1)}</span>
        {item.outputName && <strong>→ {item.outputName}</strong>}
        {item.blockedReason ? <strong className="delivery-risk">{explain(item.blockedReason,zh)}</strong> :
          <small>{item.groupId ? zh?'当前定稿':'Current final' : zh?'未组版':'Ungrouped'} · {item.size} B · SHA-256 {item.sha256}</small>}
      </div>
      <button className="hub-btn" disabled={locked} onClick={()=>exclude([item.stableId])}>{zh?'排除':'Exclude'}</button>
    </div>)}
  </>
}
