import { useState, type ClipboardEvent, type DragEvent } from 'react'
import type { Drawing } from '../bridge/graph'
import { captureTransfer, type Payload } from './transfer'

type Draft = { directory?:boolean; items:Payload[]; index:number; revision?:string; parent?:string }
export function useCapture(drawing:Drawing|undefined, blocked:boolean, begin:(trigger:HTMLElement)=>void, close:()=>void) {
  const [queue,setQueue]=useState<Draft>()
  const active=queue?.items[queue.index]

  function receive(target:HTMLElement, data:DataTransfer, paste:boolean){
    if(!drawing?.canSave||blocked||queue)return
    const id=target.closest<HTMLElement>('[data-node-id]')?.dataset.nodeId
    const node=drawing.nodes.find(n=>n.id===id)
    if(id&&(!node||node.state!=='ready'))return
    const directory=node?.kind==='folder'||node?.kind==='folderReference'
    const items=captureTransfer(data,paste)
    setQueue({items,directory,index:0,parent:node?.kind==='topic'?node.id:undefined,revision:drawing.revision})
    begin(target.closest<HTMLElement>('button')??target)
  }
  function open(trigger:HTMLElement,selected?:string){
    if(!drawing?.canSave||blocked||queue)return
    const topic=drawing.nodes.find(n=>n.id===selected&&n.state==='ready'&&n.kind==='topic')
    setQueue({items:[{type:'menu'}],index:0,parent:topic?.id,revision:drawing.revision})
    begin(trigger)
  }
  function choose(items:Payload[]){
    if(queue&&items.length)setQueue({...queue,items})
  }
  function onPaste(e:ClipboardEvent<HTMLElement>){
    const target=e.target as HTMLElement
    if(target.closest('input,textarea,select,[contenteditable],.fw-graph-panel')||!target.closest('.fw-graph-board'))return
    e.preventDefault()
    receive(target,e.clipboardData,true)
  }
  function onDrop(e:DragEvent<HTMLElement>){
    e.preventDefault()
    const target=e.target as HTMLElement
    if(target.closest('.fw-graph-board')&&!target.closest('input,textarea,select,[contenteditable]'))receive(target,e.dataTransfer,false)
  }
  function onDragOver(e:DragEvent<HTMLElement>){
    e.preventDefault()
    e.dataTransfer.dropEffect=!blocked&&drawing?.canSave&&(e.target as HTMLElement).closest('.fw-graph-board')?'copy':'none'
  }
  function keep(){if(queue)setQueue({...queue,directory:false})}
  function cancel(){setQueue(undefined);close()}
  function advance(saved=false){
    if(!queue||queue.index===queue.items.length-1){cancel();return}
    setQueue({...queue,index:queue.index+1,revision:saved?undefined:queue.revision})
  }
  return {open,choose,onPaste,onDrop,onDragOver,queue,active,cancel,keep,advance,clear:()=>setQueue(undefined)}
}
