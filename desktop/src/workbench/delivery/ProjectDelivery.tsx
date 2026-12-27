import { ArrowLeft } from 'lucide-react'
import { useEffect, useState } from 'react'
import type { HubProject, HubState, HubWriteGuard } from '../../bridge/hub'
import { compareDeliveries, type Difference, checkDelivery, deliveryHistory, type Report, type Summary } from '../../bridge/hubDelivery'
import type { SearchJump } from '../../bridge/hubSearch'
import { errorCode } from '../../bridge/errors'
import { useDeliveryFocus } from './focus'
import { DeliveryForm } from './DeliveryForm'
import { explain } from './messages'
import { deliveryPath, type DeliveryStart } from './sources'
import './delivery.css'

export type Props = {
  start?:DeliveryStart; session:string; state:HubState; project:HubProject; epoch:number; selection?:SearchJump
  zh:boolean; busy:boolean; blocked:boolean; readOnly:boolean; back:()=>void; onExpired:()=>void
  publish:(id:string,ack:boolean,guard:HubWriteGuard,committed:()=>void)=>Promise<void>
  navigate:(target:SearchJump)=>void
}

export function ProjectDelivery(props:Props) {
  const {start,selection,project,state,zh,epoch,busy,blocked} = props
  const [created,setCreated] = useState<string>()
  const [delta,setDelta] = useState<DeliveryStart>()
  const source = delta ?? start
  const creating = !!source && !created
  const title = creating && delta ? (zh?'增量交付':'Incremental delivery') : creating ? (zh?'打包交付':'Package delivery') : (zh?'交付记录':'Delivery history')
  return <div className="hub-page project-delivery" role="region" aria-label={title}>
    <header className="hub-topbar">
      <div className="hub-topbar-title-row">
        <button type="button" className="hub-btn hub-btn--ghost" disabled={busy} onClick={props.back}>
          <ArrowLeft size={16}/>{zh?'返回项目':'Back to project'}</button>
        <h1 className="hub-title">{title}</h1>
        <span className="hub-subtitle">{project.name}</span>
      </div>
    </header>
    {creating ? <DeliveryForm {...props} start={source} done={setCreated}/> :
      !blocked && <History {...props} incremental={next=>{setCreated(undefined);setDelta(next)}} key={JSON.stringify([epoch,state.revision,created,selection?.hitId])}
        initial={created ?? selection?.id} created={!!created}/>}
  </div>
}

function History({session,state,project,zh,initial,created,navigate,onExpired,incremental,epoch,readOnly}:Props & {incremental:(value:DeliveryStart)=>void;initial?:string;created:boolean}) {
  const [id,show] = useState(initial)
  const [rows,setRows] = useState<Summary[]>()
  const [baseline,choose] = useState('')
  const [changes,compare] = useState<Difference[]>()
  const [report,setReport] = useState<Report>()
  const [fault,setFault] = useState('')
  const [refresh,repeat] = useState(0)
  const panel = useDeliveryFocus(id,refresh)
  const scope = {spaceId:state.spaceId,projectId:project.id,expectedRevision:state.revision}
  const display = deliveryPath(state)
  useEffect(()=>{
    let valid = true
    setFault('')
    if (!id) setReport(undefined)
    const load = id ? checkDelivery(session,{...scope,deliveryId:id}).then(value=>{if (valid) setReport(value)}) :
      deliveryHistory(session,scope).then(value=>{if (valid) setRows(value)})
    void load.catch(err=>{
      if (!valid) return
      if (errorCode(err)==='STALE_SESSION') onExpired()
      else setFault(explain(errorCode(err),zh))
    })
    return ()=>{valid=false}
  },[id,refresh,session])
  useEffect(()=>{
    compare(undefined)
    if (!baseline || !id || baseline===id) return
    let live=true
    void compareDeliveries(session,{...scope,beforeId:baseline,afterId:id}).then(result=>{
      if(live) compare(result)
    },()=>{if(live)setFault(zh?'无法比较两次交付':'Cannot compare deliveries')})
    return ()=>{live=false}
  },[baseline,id,session,refresh])
  const reload = () => { setRows(undefined); setReport(undefined); repeat(n=>n+1) }
  const summary = (row:Summary) => <div className="delivery-text">
    <strong>{row.outputName}</strong>
    <span>{row.recipient} · {row.purpose}</span>
    <small>{new Date(row.createdAt).toLocaleString(zh?'zh-CN':'en')} · {row.mode==='zip'?'ZIP':zh?'文件夹':'Folder'} · {row.count} {zh?'项':'items'}</small>
  </div>
  return <section className="delivery-body" ref={panel} tabIndex={-1}>
    <div className="delivery-inline">
      {id && <button className="hub-btn" onClick={()=>{show(undefined);setRows(undefined)}}>{zh?'全部交付记录':'All deliveries'}</button>}
      <button className="hub-btn" onClick={reload}>{zh?'重新核对':'Refresh'}</button>
      {created && initial===id && <span role="status">{zh?'已生成本地交付包，未自动发送。':'Package created locally. Nothing was sent.'}</span>}
    </div>
    {fault ? <span role="alert">{fault}</span> : id ? report ? <>
      {summary(report.record)}
      {baseline && baseline!==id && <section aria-label={zh?'两次交付差异':'Delivery differences'}>
        <h2>{zh?'与所选基线比较':'Compared with baseline'}</h2>
        <p>{zh?'按交付清单核对。移出仅表示本次未交付，不会删除原件。':'Removed means absent from this shipment. Originals are retained.'}</p>
        {changes?.map(row=><div key={JSON.stringify([row.folderId,row.stableId])}>
          {zh ? ({added:'新增',removed:'移出',content:'内容变化',metadata:'名称或定稿变化',same:'未变'})[row.change] : row.change} · {row.name}
        </div>)}
      </section>}
      {!readOnly && <button className="hub-btn" disabled={!report.items.some(i=>i.status==='changed' && i.target)}
        onClick={()=>incremental({scope,epoch,baseline:report.record.deliveryId,
          inputs:report.items.flatMap(row=>row.status==='changed' && row.target ? [{
            folderId:row.folderId,kind:'file' as const,listedId:row.stableId,relPath:row.target.relPath,
          }] : [])})}>
        {zh?'相对此批次，增量交付当前已变更的原件':'Resend files changed since this delivery'}
      </button>}
      {report.record.notes && <p>{report.record.notes}</p>}
      <strong className={report.packageStatus==='verified'?'delivery-ok':'delivery-risk'}>
        {report.packageStatus==='verified' ? zh?'交付包校验通过':'Package verified' : report.packageStatus==='changed' ?
          zh?'交付包已变化或缺失':'Package changed or missing' : zh?'交付包暂不可核实':'Package unavailable'}</strong>
      {report.items.map(row=>{
        const target = row.status!=='unavailable' && row.target && display(row.target) ? row.target : undefined
        return <div className="delivery-row" key={row.stableId}>
          <div className="delivery-text">
            <strong>{row.outputName}</strong>
            <span>{row.status==='unchanged' ? zh?'与交付时一致':'Matches delivery' : row.status==='changed' ?
              zh?'交付后已修改':'Changed since delivery' : zh?'原件暂不可核实':'Source unavailable'}</span>
            {row.finalChanged && <span className="delivery-risk">{zh?'定稿或版本组已变化':'Final or group changed'}</span>}
            {target && <small>{display(target)}</small>}
            <small>{row.size} B · SHA-256 {row.sha256}</small>
          </div>
          {target && <div className="delivery-inline">
            <button className="hub-btn" onClick={()=>navigate({kind:'file',id:target.stableId,projectId:project.id,
              folderId:target.folderId,relPath:target.relPath,catalogRevision:target.catalogRevision,hitId:crypto.randomUUID(),revision:state.revision})}>
              {row.status==='changed'? zh?'定位当前原件':'Locate current file':zh?'定位原件':'Locate source'}</button>
            {row.groupId && <button className="hub-btn" onClick={()=>navigate({kind:'version',id:row.groupId!,projectId:project.id,deliveredFinalId:row.finalId ?? undefined,
              folderId:null,relPath:null,catalogRevision:null,hitId:crypto.randomUUID(),revision:state.revision})}>
              {zh?'查看版本组':'View versions'}</button>}
          </div>}
        </div>
      })}
    </> : <p>{zh?'正在核对交付包与原件…':'Checking package and sources…'}</p> :
      !rows ? <p>{zh?'正在读取…':'Loading…'}</p> : rows.length ? rows.map(row=>
        <div className="delivery-row" key={row.deliveryId}>{summary(row)}
          <button className="hub-btn" aria-pressed={baseline===row.deliveryId}
            onClick={()=>choose(prev=>prev===row.deliveryId?'':row.deliveryId)}>{baseline===row.deliveryId
              ? (zh?'已选基线':'Baseline selected') : (zh?'设为比较基线':'Set baseline')}</button>
          <button className="hub-btn" onClick={()=>show(row.deliveryId)}>{zh?'核对交付':'Check delivery'}</button>
        </div>) : <p>{zh?'暂无交付记录。右键单击项目中的文件或目录即可打包交付。':'No deliveries. Right-click a file or folder in this project to get started.'}</p>}
  </section>
}
