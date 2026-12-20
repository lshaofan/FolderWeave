import { useGraphSearch, type GraphHit } from '../bridge/graphSearch'
import { graphKey } from './bookmarks'
import { useEffect, useRef, useState } from 'react'
import type { FolderPage } from '../bridge/folder'
import { readOverview } from '../bridge/overview'
import { readCatalog, readMetadata, type Scope } from '../bridge/catalog'
import { readSmart } from '../bridge/smart'
import { errorCode } from '../bridge/errors'
import type { CommandTarget } from '../commands/model'

export type Destination =
  | { kind:'graph'; hit:GraphHit }
  | { kind: 'root'; page: FolderPage }
  | { kind: 'canvas'; page: FolderPage; canvasId: string }
  | { kind: 'entry'; page: FolderPage; recordId: string }
  | { kind: 'template'; page: FolderPage; scope: Scope; templateId: string }
  | { kind: 'smart'; smartId: string }

type Props = {
  session?: string
  pages: FolderPage[]
  overview: boolean
  metadata: boolean
  graph: boolean
  smart: boolean
  language: 'zh'|'en'
  onExpired: () => void
  open: (destination: Destination) => Promise<boolean>
}
type Projection = { pages: FolderPage[]; targets: CommandTarget[]; failed: boolean }

// 最近与收藏只记标识，名称和跳转意图只在面板打开时从当前授权重建。
export function useNavigationTargets({session,pages,overview,metadata,smart,graph,language,onExpired,open}: Props) {
  const [keys,setKeys] = useState<string>()
  const visible=keys!==undefined
  const [projection,setProjection] = useState<Projection>()
  const callbacks = useRef({open,onExpired})
  callbacks.current = {open,onExpired}
  const zh = language === 'zh'
  useEffect(()=>{
    if(!visible || !session){setProjection(undefined);return}
    let epoch = 0
    let blurred = false
    const hide = ()=>{epoch++;setProjection(undefined)}
    const blur = ()=>{blurred=true;hide()}
    const focus = ()=>{blurred=false;refresh()}
    const refresh = ()=>{
      hide()
      if(blurred||document.hidden)return
      const current = epoch
      function command(id:string,label:string,detail:string,destination:Destination):CommandTarget{
        return {id,label,detail,run:()=>current===epoch && callbacks.current.open(destination)}
      }
      const requests: Promise<CommandTarget[]>[] = []
      if(overview)for(const page of pages){
        requests.push(readOverview(session,page.cursor).then(view=>{
          if(view?.version!==1)throw {code:'UNSUPPORTED_VERSION'}
          return view.canvases.map(canvas=>command('canvas:'+page.layoutKey+':'+canvas.id,canvas.name,
            (zh?'画布':'Canvas')+' · '+page.breadcrumbs[0],{kind:'canvas',page,canvasId:canvas.id}))
        }))
      }
      const saved=keys?.split(',')??[]
      for(const page of pages){
        const prefix='entry:'+page.layoutKey+':'
        const requested=new Set(saved.filter(id=>id.startsWith(prefix)).map(id=>id.slice(prefix.length)))
        if(!requested.size)continue
        requests.push(readCatalog(session,page.cursor).then(catalog=>{
          if(!catalog)throw {code:'READ_FAILED'}
          return catalog.records.filter(item=>item.state==='present' && requested.has(item.id)).map(item=>
            command(prefix+item.id,item.path.at(-1)??'',[page.breadcrumbs[0],...item.path.slice(0,-1)].join(' / '),
              {kind:'entry',page,recordId:item.id}))
        }))
      }
      if(metadata)for(const page of pages)for(const scope of ['project','space'] as const){
        requests.push(readMetadata(session,page.cursor,scope).then(panel=>{
          if(!panel?.data)return []
          if(panel.data.version!==1||panel.data.scope!==scope)throw {code:'UNSUPPORTED_VERSION'}
          return panel.data.templates.map(template=>command('template:'+page.layoutKey+':'+scope+':'+template.id,
            template.name,(zh?'属性模板':'Field template')+' · '+page.breadcrumbs[0],
            {kind:'template',page,scope,templateId:template.id}))
        }))
      }
      if(smart)requests.push(readSmart(session).then(view=>view.folders.map(item=>
        command('smart:'+item.id,item.name,zh?'智能文件夹':'Smart folder',{kind:'smart',smartId:item.id}))))
      void Promise.allSettled(requests).then(results=>{
        if(current!==epoch)return
        if(results.some(v=>v.status==='rejected' && errorCode(v.reason)==='STALE_SESSION')){
          callbacks.current.onExpired()
          return
        }
        const targets=pages.map(page=>command('root:'+page.layoutKey,page.breadcrumbs[0]??'',
          zh?'已打开的文件夹':'Open folder',{kind:'root',page}))
        for(const result of results)if(result.status==='fulfilled')targets.push(...result.value)
        setProjection({pages,targets,failed:results.some(v=>v.status==='rejected')})
      })
    }
    const events=['folderweave-smart','folderweave-catalog','folderweave-change','visibilitychange']
    for(const event of events)window.addEventListener(event,refresh)
    window.addEventListener('focus',focus)
    window.addEventListener('blur',blur)
    refresh()
    return ()=>{
      epoch++
      for(const event of events)window.removeEventListener(event,refresh)
      window.removeEventListener('focus',focus)
      window.removeEventListener('blur',blur)
    }
  },[session,pages,visible,keys,smart,overview,metadata,zh])
  const current = visible && projection?.pages===pages ? projection : undefined
  const savedTopics=pages.flatMap(({layoutKey,tabId})=>{
    const prefix='topic:'+layoutKey+':'
    return (keys?.split(',')??[]).flatMap(id=>{
      if(!tabId||!id.startsWith(prefix))return []
      const [canvasId,nodeId]=id.slice(prefix.length).split(':')
      return canvasId&&nodeId?[{tabId,canvasId,nodeId}]:[]
    })
  })
  const topics=useGraphSearch(session??'',visible&&graph&&pages.length?'':undefined,onExpired,undefined,savedTopics)
  const extra=topics.hits.flatMap(hit=>{
    if(hit.kind!=='topic')return []
    const id=graphKey(pages.find(p=>p.tabId===hit.tabId),hit)
    return id?[{id,label:hit.label,detail:(zh?'主题':'Topic')+' · '+hit.detail,
      run:()=>callbacks.current.open({kind:'graph',hit})}]:[]
  })
  return {setKeys,targets:current?.targets.concat(extra),loading:visible&&(!current||topics.loading),
    failed:current?.failed||topics.failed}
}
