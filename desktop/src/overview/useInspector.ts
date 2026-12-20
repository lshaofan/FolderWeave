import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import { rootId, type Directory } from './directory'

export function useInspector(graph:Directory, selected:string, enabled:boolean, loaded:boolean) {
  const [open,setOpen]=useState(false)
  const [pinned,setPinned]=useState<string>()
  const layout=useRef<HTMLDivElement>(null)
  const returnFocus=useRef(false)
  const item=graph.byId.get(pinned??selected)
  const entry=enabled&&open&&item?.state==='present'?item:undefined

  useEffect(()=>{
    if(!enabled||(loaded&&item?.state!=='present')){
      setOpen(false)
      setPinned(undefined)
    }
  },[enabled,loaded,item])

  useLayoutEffect(()=>{
    if(entry||!returnFocus.current)return
    returnFocus.current=false
    const buttons=layout.current?.querySelectorAll<HTMLElement>('.ov-body button[data-node-id],.ov-body button[data-entry-id]')
    const current=Array.from(buttons??[]).find(button=>(button.dataset.nodeId??button.dataset.entryId)===selected)
    current?.focus({preventScroll:true})
    current?.scrollIntoView?.({block:'nearest',inline:'nearest'})
  },[entry,selected])

  function close(){
    returnFocus.current=!!entry
    setOpen(false)
    setPinned(undefined)
    return !!entry
  }
  function show(id:string){
    if(!enabled||pinned)return
    setOpen(id!==rootId&&graph.byId.get(id)?.state==='present')
  }
  return {entry,layout,show,close,pinned:!!pinned,pin:(value:boolean)=>setPinned(value?selected:undefined)}
}
