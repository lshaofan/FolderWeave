import { invoke } from '@tauri-apps/api/core'
import { useCallback, useEffect, useRef, useState } from 'react'
import { errorCode } from './errors'

type Canvas = { tabId:string; canvasId:string; revision:string }
type Origin = Canvas & { nodeId:string }
type Exact = Canvas & { nodeId?:string; edgeId?:string }
export type GraphHit = Exact & { kind:'canvas'|'topic'|'node'|'edge'; label:string; detail:string }
type Saved = Omit<Origin,'revision'>
type Page = { version:1; hits:GraphHit[]; truncated:boolean }

export async function graphSearch(session:string, query:string, backlinks?:Origin, subscriptionId?:string, exact?:Exact,saved?:Saved[]) {
  const page=await invoke<Page>('graph_search',{version:1,session,query,backlinks,subscriptionId,exact,saved})
  if(page?.version!==1||!Array.isArray(page.hits))throw {code:'UNSUPPORTED_VERSION'}
  return page
}

export async function resolveHit(session:string,hit:GraphHit){
  const {tabId,canvasId,revision,nodeId,edgeId}=hit
  const {hits}=await graphSearch(session,'',undefined,undefined,{tabId,canvasId,revision,nodeId,edgeId})
  return hits.find(h=>h.tabId===tabId && h.canvasId===canvasId && h.revision===revision &&
    h.nodeId===nodeId && h.edgeId===edgeId && h.kind===hit.kind)
}

export function useGraphSearch(session:string,query:string|undefined,onExpired:()=>void,backlinks?:Origin,saved?:Saved[]){
  const {tabId,canvasId,nodeId,revision}=backlinks??{}
  const wanted=JSON.stringify(saved??[])
  const identity=query===undefined?undefined:JSON.stringify([query,tabId,canvasId,nodeId,revision,wanted])
  return useObservedHits(session,identity,onExpired,async(subscription,current)=>{
    const origin=tabId&&canvasId&&nodeId&&revision?{tabId,canvasId,nodeId,revision}:undefined
    const page=await graphSearch(session,query!,origin,subscription)
    if(!page.truncated||query!==''||origin)return page
    const seen=new Set(page.hits.map(hit=>JSON.stringify([hit.tabId,hit.canvasId,hit.nodeId])))
    const extra=(saved??[]).filter(hit=>!seen.has(JSON.stringify([hit.tabId,hit.canvasId,hit.nodeId])))
    const hits=page.hits.slice()
    for(let i=0;i<extra.length&&current();i+=256){
      const savedPage=await graphSearch(session,'',undefined,undefined,undefined,extra.slice(i,i+256))
      hits.push(...savedPage.hits)
    }
    return {...page,hits}
  })
}

// 目录和画布共用一次性观察。identity 包含本次请求的所有筛选字段。
export function useObservedHits(session:string,identity:string|undefined,onExpired:()=>void,
  read:(subscriptionId:string,current:()=>boolean)=>Promise<Page>){
  const [reply,setReply]=useState<{key:string;page?:Page}>()
  const [attempt,setAttempt]=useState(0)
  const retry=useCallback(()=>{setReply(undefined);setAttempt(n=>n+1)},[])
  const expire=useRef(onExpired)
  expire.current=onExpired
  const key=JSON.stringify([session,identity,attempt])
  useEffect(()=>{
    setReply(undefined)
    if(identity===undefined||!session)return
    let active:string|undefined
    let timer:number|undefined
    let blurred=false
    const cancel=(subscriptionId:string)=>void invoke('graph_search_cancel',{version:1,session,subscriptionId}).catch(()=>{})
    function clear(){
      window.clearTimeout(timer)
      if(active)cancel(active)
      active=undefined
    }
    function refresh(event?:Event){
      if(event?.type==='folderweave-graph-search' && (event as CustomEvent).detail?.subscriptionId!==active)return
      if(event?.type==='blur')blurred=true
      if(event?.type==='focus')blurred=false
      clear()
      setReply(undefined)
      if(blurred||document.hidden)return
      timer=window.setTimeout(()=>{
        const subscription=crypto.randomUUID()
        active=subscription
        void read(subscription,()=>active===subscription).then(page=>{
          if(active===subscription)setReply({key,page})
          else cancel(subscription)
        },error=>{
          if(active!==subscription)return
          if(errorCode(error)==='STALE_SESSION')expire.current()
          else setReply({key})
        })
      },100)
    }
    const events=['folderweave-graph-search','folderweave-change','folderweave-smart','folderweave-catalog','focus','blur','visibilitychange']
    for(const event of events)window.addEventListener(event,refresh)
    refresh()
    return ()=>{
      clear()
      for(const event of events)window.removeEventListener(event,refresh)
    }
  },[key,session,identity])
  const current=identity!==undefined&&reply?.key===key?reply:undefined
  return {hits:current?.page?.hits??[],truncated:current?.page?.truncated??false,
    loading:identity!==undefined&&!current,failed:!!current&&!current.page,retry}
}
