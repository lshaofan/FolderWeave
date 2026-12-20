import { useEffect, useRef, useState } from 'react'
import { readGraphTargets, type Edit, type Target } from '../bridge/graph'
import type { FolderPage } from '../bridge/folder'
import { errorCode } from '../bridge/errors'
import { fitsImage } from './imageSize'
import { captureTransfer, validContent, type Payload } from './transfer'
import { dismissOnEscape } from './NodeEditor'
import '../styles/capture.css'

const words={
  zh:{
    title:'收集到画布',add:'添加到画布',cancel:'取消',skip:'跳过',format:'内容类型',body:'内容',
    text:'文本',rich:'富文本（简化标记）',code:'代码',link:'网页链接',invalid:'请检查内容或网址。文本限 64 KiB，网址限 4 KiB。',
    directory:'真实目录操作',copy:'复制到目录',move:'移动到目录',keep:'仅在画布引用',blocked:'当前未授权复制或移动，原件将留在原处。',
    source:'来源目录',target:'确认引用目标',pick:'授权来源目录',empty:'请选择原件所在的文件夹。',choose:'选择原件',
    loading:'正在核对来源…',failed:'无法核对来源，请重选目录。',changed:'画布已变化，请取消后重新添加。',
    unsupported:'无法识别内容，请粘贴文字或拖入本地文件。',many:'一次最多收集 32 项。',size:'内容超出容量限制。',
    attach:'保存为图片附件',imageError:'图片无法读取或大于 6 MiB。',file:'文件引用',folder:'文件夹引用',retry:'重试',
  },
  en:{
    title:'Collect on canvas',add:'Add to canvas',cancel:'Cancel',skip:'Skip',format:'Content type',body:'Content',
    text:'Text',rich:'Rich text (simple markup)',code:'Code',link:'Web link',invalid:'Check the content or URL. Limit 64 KiB for text and 4 KiB for links.',
    directory:'Folder action',copy:'Copy to folder',move:'Move to folder',keep:'Reference on canvas only',blocked:'Copy and move are not authorized. Originals will stay in place.',
    source:'Source folder',target:'Confirm reference target',pick:'Authorize source folder',empty:'Choose the folder containing the original.',choose:'Select the original',
    loading:'Checking the source…',failed:'Cannot verify the source. Choose a folder again.',changed:'The canvas changed. Cancel and add again.',
    unsupported:'Paste text or drop a local file.',many:'Collect up to 32 items at once.',size:'Content exceeds the size limit.',
    attach:'Save as an image attachment',imageError:'Cannot read image or it exceeds 6 MiB.',file:'File reference',folder:'Folder reference',retry:'Retry',
  },
}

type Entry=Extract<Payload,{type:'entry'}>
type Props={
  language:'zh'|'en'; item:Payload; position:string; parent?:string; onKeep?:()=>void
  onChoose:(items:Payload[])=>void
  scope:Parameters<typeof readGraphTargets>[0]; pages:FolderPage[]; page:FolderPage
  subscriptionId?:string; serial:number; busy:boolean; disabled:boolean; obscured:boolean; changed:boolean
  onPick?:()=>Promise<FolderPage|undefined>; onSave:(edit:Edit)=>void; onCancel:()=>void; onSkip?:()=>void; onExpired:()=>void
}
export function Capture(props:Props){
  const {language,item,position,parent,onCancel,onSave,onSkip,onKeep,busy,disabled,obscured,changed}=props
  const t=words[language]
  const [format,setFormat]=useState(item.type==='text'?item.format:'text')
  const [value,setValue]=useState(item.type==='text'?item.content:'')
  const [attach,setAttach]=useState(item.type==='entry'&&item.attach)
  const [source,setSource]=useState(props.page.tabId??'')
  const composing=useRef(false)
  const ready=validContent(format,value)
  const submit=(edit:Edit)=>{
    if(!busy&&!changed&&!disabled&&!obscured&&!composing.current)onSave(edit)
  }
  if(obscured)return null
  return <section className="fw-graph-panel fw-capture" aria-label={t.title}
      onKeyDown={e=>{if(!composing.current)dismissOnEscape(e,busy,onCancel)}}>
    <h4>{t.title} {position}</h4>
    {changed?<p role="alert">{t.changed}</p>:onKeep?<><p>{t.directory}</p>
      <button disabled>{t.copy}</button><button disabled>{t.move}</button>
      <p role="status">{t.blocked}</p><button onClick={onKeep} disabled={disabled||busy}>{t.keep}</button></>
    :item.type==='menu'?<>
      <button autoFocus onClick={()=>props.onChoose([{type:'text',format:'text',content:''}])}>{t.text}</button>
      {(['file','folder'] as const).map(kind=><button key={kind}
        onClick={()=>props.onChoose([{type:'entry',kind,name:'',attach:false}])}>{t[kind]}</button>)}
      <label>{t.attach}<input type="file" accept="image/png,image/jpeg" onChange={e=>{
        const file=e.target.files?.[0]
        if(file)props.onChoose(captureTransfer({files:e.target.files} as DataTransfer,true))
      }}/></label>
    </>:item.type==='invalid'?<p role="alert">{t[item.reason]}</p>
    :item.type==='entry'?<EntryCapture {...props} {...{attach,setAttach,source,setSource}} item={item} onSave={submit}/>:<>
      <label>{t.format}<select value={format} disabled={busy} onChange={e=>setFormat(e.target.value as typeof format)}>
        {(['text','rich','code','link'] as const).map(k=><option key={k} value={k}>{t[k]}</option>)}
      </select></label>
      <label>{t.body}<textarea value={value} autoFocus spellCheck={false} rows={6} disabled={busy}
        data-code={format==='code'} onCompositionStart={()=>{composing.current=true}} onCompositionEnd={()=>{composing.current=false}}
        onChange={e=>setValue(e.target.value)}/></label>
      {!ready&&<p role="alert">{t.invalid}</p>}
      <button className="fw-graph-primary" disabled={!ready||busy||disabled}
        onClick={()=>submit({op:'capture',parent,format,content:value})}>{t.add}</button>
    </>}
    <div className="fw-graph-actions">
      {onSkip&&!changed&&<button disabled={busy} onClick={onSkip}>{t.skip}</button>}
      <button disabled={busy} onClick={onCancel}>{t.cancel}</button>
    </div>
  </section>
}

function EntryCapture(props:Props & {item:Entry; attach:boolean; source:string; setAttach:(v:boolean)=>void; setSource:(v:string)=>void}){
  const {item,language,pages,onPick,onSave,disabled,busy,parent}=props
  const t=words[language]
  const {attach,setAttach,source,setSource}=props
  const [image,setImage]=useState<string>()
  const [decoded,setDecoded]=useState(false)
  const [picking,setPicking]=useState(false)
  const [failed,setFailed]=useState(false)
  const current=pages.find(p=>p.tabId===source)
  useEffect(()=>{
    if(!attach||!item.file)return
    if(item.file.size>6*1024*1024){setImage('');return}
    const reader=new FileReader()
    reader.onload=()=>{
      const bytes=typeof reader.result==='string'?reader.result.split(',')[1]??'':''
      setImage(item.image&&fitsImage(bytes,item.image)?bytes:'')
    }
    reader.onerror=()=>setImage('')
    reader.readAsDataURL(item.file)
    return ()=>{reader.onload=reader.onerror=null; reader.abort()}
  },[attach,item])
  async function pick(){
    if(!onPick||picking)return
    setPicking(true);setFailed(false)
    try{
      const next=await onPick()
      if(next?.tabId)setSource(next.tabId)
      else setFailed(true)
    } finally {setPicking(false)}
  }
  return <>
    <bdi>{item.name}</bdi>
    {item.image&&<label className="fw-capture-check"><input type="checkbox" checked={attach} disabled={busy}
      onChange={e=>setAttach(e.target.checked)}/>{t.attach}</label>}
    {attach&&item.image?<>
      {image===undefined?<span role="status">{t.loading}</span>:image?
        <img onLoad={()=>setDecoded(true)} onError={()=>{setImage('');setDecoded(false)}} src={'data:image/'+item.image+';base64,'+image} alt={item.name}/>:<p role="alert">{t.imageError}</p>}
      <button className="fw-graph-primary" disabled={disabled||busy||!image||!decoded}
        onClick={()=>{if(item.image&&image)onSave({op:'capture',format:item.image,content:image,parent})}}>{t.add}</button>
    </>:<>
      <label>{t.source}<select value={source} disabled={picking||busy} onChange={e=>setSource(e.target.value)}>
        {pages.map((p,i)=><option key={p.tabId} value={p.tabId}>{i+1}. {p.breadcrumbs[0]}</option>)}
      </select></label>
      {onPick&&<button disabled={picking||busy} onClick={()=>void pick()}>{t.pick}</button>}
      {failed&&<p role="status">{t.empty}</p>}
      {current?.tabId&&props.subscriptionId&&!picking&&<Reference key={JSON.stringify([source,current.cursor,props.serial,props.subscriptionId])}
        {...props} tabId={current.tabId} subscriptionId={props.subscriptionId}/>}
    </>}
  </>
}

function Reference({item,tabId,scope,subscriptionId,onExpired,language,parent,onSave,busy,disabled}:Props & {item:Entry;tabId:string;subscriptionId:string}){
  const t=words[language]
  const [list,setList]=useState<Target[]>()
  const [failure,setFailure]=useState(false)
  const [choice,setChoice]=useState('')
  const [retry,setRetry]=useState(0)
  const {session,cursor,canvasId}=scope
  useEffect(()=>{
    let live=true
    void readGraphTargets({session,cursor,canvasId},tabId,subscriptionId).then(data=>{
      if(!live)return
      setList(data.targets.filter(entry=>entry.kind===item.kind&&(!item.name||entry.path.at(-1)?.normalize()===item.name.normalize())))
    }).catch(reason=>{
      if(!live)return
      if(errorCode(reason)==='STALE_SESSION')onExpired()
      else setFailure(true)
    })
    return ()=>{live=false}
  },[session,cursor,canvasId,tabId,subscriptionId,item,retry])
  if(failure)return <p role="alert">{t.failed}<button onClick={()=>{setFailure(false);setRetry(n=>n+1)}}>{t.retry}</button></p>
  if(!list)return <span role="status">{t.loading}</span>
  if(!list.length)return <span role="status">{t.empty}</span>
  return <>
    <label>{t.target}<select value={choice} disabled={busy} onChange={e=>setChoice(e.target.value)}>
      <option value="">{t.choose}</option>
      {list.map(entry=><option key={entry.id} value={entry.id}>{entry.path.join(' / ')}</option>)}
    </select></label>
    {choice&&<bdi>{list.find(entry=>entry.id===choice)?.path.join(' / ')}</bdi>}
    <button className="fw-graph-primary" disabled={!choice||disabled||busy}
      onClick={()=>onSave({op:'capture',format:item.kind,content:choice,parent})}>{t.add}</button>
  </>
}
