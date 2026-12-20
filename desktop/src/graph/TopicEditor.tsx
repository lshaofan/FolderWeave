import { useRef, useState } from 'react'
import type { Edit } from '../bridge/graph'
import { dismissOnEscape, FormActions } from './NodeEditor'
import type { GraphCopy } from './copy'

export type TopicEdit = { kind:'child'|'sibling'|'rename'; id:string; label:string; revision:string; parent?:string }
export function TopicEditor({topic,t,language,busy,obscured,disabled,changed,onCancel,onSave}:{
  topic:TopicEdit; t:GraphCopy; language:'zh'|'en'; busy:boolean; obscured:boolean; disabled:boolean; changed:boolean
  onCancel:()=>void; onSave:(edit:Edit)=>void
}){
  const [value,setValue]=useState(topic.label)
  const composing=useRef(false)
  if(obscured)return null
  const label=value.trim()
  const invalid=!label||[...label].length>200||/[\p{Cc}\p{Cs}]/u.test(label)
  const title=(language==='zh'?{child:'添加子主题',sibling:'添加同级主题',rename:'重命名节点'}:
    {child:'Add child topic',sibling:'Add sibling topic',rename:'Rename node'})[topic.kind]
  return <form className="fw-graph-panel" aria-label={title} onKeyDown={e=>{
    if(composing.current||e.nativeEvent.isComposing){ if(e.key==='Enter')e.preventDefault();return }
    dismissOnEscape(e,busy,onCancel)
  }} onSubmit={e=>{
    e.preventDefault()
    if(!composing.current&&!busy&&!disabled&&!invalid&&!changed)
      onSave(topic.kind==='rename'?{op:'rename',id:topic.id,label}:{op:'branch',parent:topic.parent,label})
  }}>
    <h4>{title}</h4>
    <label>{t.name}<input autoFocus autoComplete="off" onFocus={e=>e.target.select()} value={value}
      onCompositionStart={()=>{composing.current=true}} onCompositionEnd={()=>{composing.current=false}}
      onChange={e=>setValue(e.target.value)} disabled={busy}/></label>
    {changed?<p role="alert">{t.stale}</p>:!!value&&invalid&&<p role="alert">{t.nameError}</p>}
    <FormActions t={topic.kind==='rename'?{...t,add:language==='zh'?'保存':'Save'}:t}
      busy={busy} disabled={disabled||invalid||changed} onCancel={onCancel}/>
  </form>
}
