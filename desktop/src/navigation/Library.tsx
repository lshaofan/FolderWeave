import { ChevronRight, History, Settings2, Star, X, Trash2 } from 'lucide-react'
import { useState } from 'react'
import { copy } from '../commands/copy'
import type { CommandTarget } from '../commands/model'
import type { Commands } from '../commands/useCommands'

export function Library({commands,language,open,toggle,drawer}:{
  commands:Commands; language:'zh'|'en'; open:boolean; drawer?:boolean; toggle:()=>void
}){
  const t=copy[language]
  const {preferences,blocked}=commands
  const [failed,setFailed]=useState(false)
  const targets=new Map(commands.targets.map(row=>[row.id,row]))
  async function visit(row:CommandTarget){
    setFailed(false)
    try{
      if(await row.run()===false)setFailed(true)
      else {commands.record(row.id);if(drawer)toggle()}
    }catch{setFailed(true)}
  }
  const groups=preferences.groups.flatMap(group=>{
    if(group.hidden)return []
    const rows=preferences[group.id].flatMap(id=>targets.get(id)??[])
    if(group.sort==='name')rows.sort((a,b)=>a.label.localeCompare(b.label,language))
    if(!rows.length)return []
    return <section key={group.id}>
      <button aria-label={t[group.id]} title={t[group.id]} aria-expanded={!group.collapsed}
        onClick={()=>commands.setGroup(group.id,{collapsed:!group.collapsed})}>
        <ChevronRight/><span>{t[group.id]}</span>
      </button>
      {!group.collapsed&&rows.map(row=><button key={row.id} disabled={blocked} onClick={()=>void visit(row)}
        title={[row.label,row.detail].filter(Boolean).join(' · ')} aria-label={row.label}>
        {group.id==='recent'?<History/>:<Star/>}<bdi>{row.label}</bdi>
      </button>)}
    </section>
  })
  return <>
    {drawer?<button autoFocus title={t.close} aria-label={t.close} onClick={toggle}><X/>{t.display}</button>:
    <button title={t.display} aria-label={t.display} aria-expanded={open} onClick={toggle}><Star/><span>{t.display}</span></button>}
    {open&&<div role="navigation" aria-label={t.display} className="nav-library">
      {commands.loading&&<p role="status">{t.loading}</p>}
      {groups}
      {!commands.loading&&!groups.length&&<p>{t.empty}</p>}
      {(failed||commands.failed)&&<p role="alert">{failed?t.executionFailed:t.failed}</p>}
      {!!preferences.recent.length&&<button title={t.clear} aria-label={t.clear} onClick={commands.clearHistory}><Trash2/><span>{t.clear}</span></button>}
      <button title={t.settings} aria-label={t.settings} disabled={blocked} onClick={()=>commands.show('settings')}><Settings2/><span>{t.settings}</span></button>
    </div>}
  </>
}
