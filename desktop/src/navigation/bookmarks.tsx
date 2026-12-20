import type { GraphHit } from '../bridge/graphSearch'
import { Star } from 'lucide-react'
import type { Commands } from '../commands/useCommands'
import { targetId } from '../commands/model'
import type { FolderPage } from '../bridge/folder'

export type Bookmarks=Pick<Commands,'preferences'|'toggle'|'record'>

export function entryKey(page: FolderPage|undefined,recordId: string){
  if(!page?.layoutKey||!recordId)return
  const key='entry:'+page.layoutKey+':'+recordId
  return targetId(key)?key:undefined
}

export function Favorite({bookmarks,id,name,language,disabled}:{
  bookmarks?:Bookmarks; id?:string; name:string; language:'zh'|'en'; disabled:boolean
}){
  if(!bookmarks||!id)return null
  const saved=bookmarks.preferences.favorites.includes(id)
  const label=language==='zh'?(saved?'取消收藏':'收藏'):(saved?'Remove from favorites':'Favorite')
  return <button type="button" className="nav-favorite" aria-label={label+' · '+name} title={label}
    disabled={disabled} aria-pressed={saved} onClick={()=>bookmarks.toggle('favorites',id)}>
    <Star fill={saved?'currentColor':'none'}/>
  </button>
}

export function graphKey(page:FolderPage|undefined,hit:GraphHit){
  if(!page?.layoutKey)return
  if(hit.kind==='canvas')return 'canvas:'+page.layoutKey+':'+hit.canvasId
  if(hit.kind==='topic'&&hit.nodeId)return 'topic:'+page.layoutKey+':'+hit.canvasId+':'+hit.nodeId
}
