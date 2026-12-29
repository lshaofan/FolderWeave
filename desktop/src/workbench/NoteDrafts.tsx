import { createContext, useContext, useEffect, useRef, useState, type ReactNode } from 'react'
import type { HubNoteInput, HubStickyNote } from '../bridge/hub'

type Draft = { content:string; revision:number }
type Drafts = Map<string,Draft>
type Context = { revision:number; drafts:Drafts; update:(id:string, change:(old?:Draft)=>Draft | undefined)=>void }
const DraftContext = createContext<Context | null>(null)

// 跨工作台和随手记保留同一份编辑稿。收到外窗删除时，仅留下可复制的文本。
export function NoteDrafts({children,notes,revision,visible,zh}:{
  children:ReactNode; notes:HubStickyNote[]; revision:number; visible:boolean; zh:boolean
}) {
  const [drafts,setDrafts]=useState<Drafts>(new Map())
  const update:Context['update']=(id,change)=>setDrafts(old=>{
    const next=new Map(old)
    const value=change(old.get(id))
    if (value) next.set(id,value)
    else next.delete(id)
    return next
  })
  return <DraftContext.Provider value={{drafts,revision,update}}>
    {visible && Array.from(drafts,([id,draft])=>notes.some(n=>n.id===id)?null:
      <div key={id} className="hub-save-alert" role="alert" data-search-dirty="true">
        <span>{zh?'原便签已删除，请复制未保存的内容。':'Note deleted. Copy your unsaved text.'}</span>
        <textarea readOnly className="hub-textarea" value={draft.content} aria-label={zh?'未保存的便签':'Unsaved note'}/>
        <button className="hub-btn" onClick={()=>update(id,()=>undefined)}>{zh?'放弃草稿':'Discard draft'}</button>
      </div>)}
    {children}
  </DraftContext.Provider>
}

export type SaveNote = (input:HubNoteInput,revision?:number,onCreated?:(noteId:string)=>void)=>Promise<number | undefined>
export function useNoteDraft(note:HubStickyNote, readOnly:boolean, save:SaveNote) {
  const {drafts,revision,update}=useContext(DraftContext)!
  const draft=drafts.get(note.id)
  const timer=useRef<number>(undefined)
  const pending=useRef<{draft:Draft; saved:Promise<number | undefined>}>(undefined)
  const flush=async ():Promise<number | undefined>=>{
    if (readOnly) return
    window.clearTimeout(timer.current)
    const previous=pending.current
    if (!draft) return revision
    if (previous?.draft === draft) return previous.saved
    const write=async()=>{
      const base=previous ? await previous.saved : draft.revision
      if (base===undefined) return
      const next=await save({id:note.id,content:draft.content},base)
      // 仅本次保存成功才能推进紧接着输入的下一稿，不能借用后台读取的修订。
      if (next!==undefined) update(note.id,current=>current && current.content!==draft.content
        ? {...current,revision:next} : undefined)
      return next
    }
    const request={draft,saved:write()}
    pending.current=request
    try { return await request.saved }
    finally { if (pending.current===request) pending.current=undefined }
  }
  useEffect(()=>{
    if (!draft || readOnly) return
    timer.current=window.setTimeout(()=>void flush(),600)
    return ()=>window.clearTimeout(timer.current)
    // 仅本地输入启用定时保存，外窗刷新或失败不得自动重发。
  },[draft,readOnly])
  const change=(content:string)=>update(note.id,current=>!pending.current && content===note.content
    ? undefined : {content,revision:current?.revision ?? revision})
  return { content:draft?.content ?? note.content, dirty:!!draft, flush, change }
}
