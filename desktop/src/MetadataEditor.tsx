import { useState } from 'react'
import { Bookmark, Flag, FolderClosed, Heart, Plus, Star, Tag as TagIcon } from 'lucide-react'
import { kinds, type Action, type Entry, type Field, type Kind, type Metadata, type Panel, type Tag, type Values } from './bridge/catalog'
import type { Words } from './catalogCopy'

type Props = {
  initialTemplate?: string
  t:Words, data:Metadata, projects:Panel['projects'], records:Entry[], selected:string[]
  disabled:boolean, dirty:boolean, draft:(value:boolean)=>void, commit:(action:Action)=>void
}
const icons={tag:TagIcon,star:Star,flag:Flag,bookmark:Bookmark,heart:Heart,folder:FolderClosed}
function toggle(values:string[],id:string) {
  return values.includes(id)?values.filter(v=>v!==id):[...values,id]
}
function tagPath(tag:Tag,tags:Tag[]) {
  const parts=[tag.name]
  let parent=tag.parentId
  while(parent && parts.length<=tags.length) {
    const found=tags.find(item=>item.id===parent)
    if(!found) break
    parts.unshift(found.name)
    parent=found.parentId
  }
  return parts.join(' / ')
}

export function MetadataEditor(props:Props) {
  const {t,data,disabled,dirty,draft}=props
  const [tab,setTab]=useState<'tags'|'fields'|'templates'>(props.initialTemplate?'templates':'tags')
  const [key,reset]=useState(0)
  return <>
    <div className="catalog-tabs">
      {(['tags','fields','templates'] as const).map(item=>
        <button key={item} disabled={dirty||disabled} aria-pressed={tab===item} onClick={()=>setTab(item)}>{t[item]}</button>)}
    </div>
    <fieldset className="catalog-controls" disabled={disabled||!data.canSave} key={data.revision+':'+key}>
      {tab==='tags'?<TagEditor {...props}/>:<FieldEditor {...props} templates={tab==='templates'}/>}
      {dirty && <button type="button" onClick={()=>{reset(n=>n+1);draft(false)}}>{t.clearDraft}</button>}
    </fieldset>
  </>
}

function TagEditor({data,t,selected,draft,commit}:Props) {
  const [checked,setChecked]=useState<string[]>([])
  const [task,setTask]=useState<'createTag'|'renameTag'|'mergeTag'>()
  const [name,setName]=useState('')
  const [parent,setParent]=useState('')
  const [color,setColor]=useState('#4654c8')
  const [icon,setIcon]=useState('tag')
  const source=checked[0]
  const labels=data.tags.map(tag=>({tag,label:tagPath(tag,data.tags)})).sort((a,b)=>a.label.localeCompare(b.label))
  function save(){
    if(task==='createTag') commit({op:task,name:name.trim(),parentId:parent||null,color,icon})
    if(task==='renameTag'&&source) commit({op:task,id:source,name:name.trim()})
    if(task==='mergeTag'&&source&&parent) commit({op:task,id:source,into:parent})
  }
  if(task) return <form onSubmit={e=>{e.preventDefault();save()}}>
    <h2>{t[task]}</h2>
    {source&&task!=='createTag' && <strong>{labels.find(row=>row.tag.id===source)?.label}</strong>}
    {task!=='mergeTag' && <label>{task==='renameTag'?t.rename:t.name}
      <input autoFocus required maxLength={80} value={name} onChange={e=>setName(e.target.value)}/></label>}
    {task!=='renameTag' && <label>{task==='mergeTag'?t.into:t.parent}
      <select required={task==='mergeTag'} value={parent} onChange={e=>setParent(e.target.value)}>
        <option value="">{t.none}</option>
        {labels.filter(({tag})=>task!=='mergeTag'||tag.id!==source).map(({tag,label})=>
          <option key={tag.id} value={tag.id}>{label}</option>)}
      </select></label>}
    {task==='createTag' && <div className="catalog-line">
      <label>{t.color}<input type="color" value={color} onChange={e=>setColor(e.target.value)}/></label>
      <label>{t.icon}<select value={icon} onChange={e=>setIcon(e.target.value)}>
        {Object.keys(icons).map((key,i)=><option key={key} value={key}>{t.icons[i]}</option>)}
      </select></label>
    </div>}
    <button className="primary">{t.save}</button>
  </form>
  return <>
    <div className="catalog-line">
      {(['createTag','renameTag','mergeTag'] as const).map(op=>
        <button key={op} type="button" disabled={op!=='createTag'&&(checked.length!==1||(op==='mergeTag'&&labels.length<2))}
          onClick={()=>{setTask(op);draft(true)}}>{op==='createTag'&&<Plus/>}{t[op]}</button>)}
    </div>
    {data.canUndoMerge && <button onClick={()=>commit({op:'undoMerge'})}>{t.undo}</button>}
    {!labels.length && <p>{t.emptyTag}</p>}
    {labels.map(({tag,label})=>{
      const Icon=icons[tag.icon as keyof typeof icons]??TagIcon
      return <label key={tag.id} className="catalog-tag">
        <input type="checkbox" aria-label={t.selectLabel+' '+label} checked={checked.includes(tag.id)}
          onChange={()=>setChecked(toggle(checked,tag.id))}/>
        <Icon size={16} color={tag.color}/><bdi>{label}</bdi><small>{tag.count}</small>
      </label>
    })}
    {!!labels.length && <div className="catalog-line">
      {[false,true].map(remove=><button key={String(remove)} disabled={!checked.length||!selected.length}
        onClick={()=>commit({op:'tag',tagIds:checked,recordIds:selected,remove})}
        className={remove?'':'primary'}>{remove?t.remove:t.add}</button>)}
    </div>}
  </>
}

function FieldEditor(props:Props & {templates:boolean}) {
  const {t,data,draft,commit,selected,templates,dirty}=props
  const [creating,setCreating]=useState(false)
  const [name,setName]=useState('')
  const [kind,setKind]=useState<Kind>('text')
  const [options,setOptions]=useState('')
  const [fieldIds,setIds]=useState<string[]>([])
  const [template,setTemplate]=useState('')
  const [values,setValues]=useState<Values>({})
  const choice=kind==='singleSelect'||kind==='multiSelect'
  const title=templates?t.createTemplate:t.createField
  if(creating) return <form onSubmit={e=>{
    e.preventDefault()
    commit(templates?{op:'createTemplate',name:name.trim(),fieldIds}:
      {op:'createField',name:name.trim(),kind,options:choice?options.split('\n').map(v=>v.trim()).filter(Boolean):[]})
  }}>
    <h2>{title}</h2>
    <label>{t.name}<input autoFocus required value={name} maxLength={80} onChange={e=>setName(e.target.value)}/></label>
    {templates?data.fields.map(field=><label className="catalog-tag" key={field.id}>
      <input type="checkbox" checked={fieldIds.includes(field.id)} onChange={()=>setIds(toggle(fieldIds,field.id))}/>{field.name}
    </label>):<>
      <label>{t.kind}<select value={kind} onChange={e=>setKind(e.target.value as Kind)}>
        {kinds.map(value=><option key={value} value={value}>{t.types[value]}</option>)}
      </select></label>
      {choice&&<label>{t.options}<textarea required value={options} onChange={e=>setOptions(e.target.value)}/></label>}
    </>}
    <button className="primary" disabled={templates&&!fieldIds.length}>{t.save}</button>
  </form>
  const active=data.templates.find(item=>item.id===template)
  const assignments=new Map(data.assignments.map(a=>[a.recordId,a.values]))
  return <>
    <button type="button" disabled={dirty||(templates&&!data.fields.length)} onClick={()=>{setCreating(true);draft(true)}}><Plus/>{title}</button>
    {!data.fields.length && <p>{t.emptyField}</p>}
    {templates?data.templates.map(item=><section key={item.id}
      aria-current={item.id===props.initialTemplate||undefined}
      ref={el=>{if(el&&item.id===props.initialTemplate)el.scrollIntoView?.({block:'nearest'})}}>
      <strong>{item.name}</strong>
      <p>{data.fields.filter(field=>item.fieldIds.includes(field.id)).map(field=>field.name).join(' · ')}</p>
    </section>):<>
      {!!data.templates.length && <label>{t.template}<select disabled={dirty} value={template} onChange={e=>setTemplate(e.target.value)}>
        <option value="">{t.allFields}</option>
        {data.templates.map(item=><option key={item.id} value={item.id}>{item.name}</option>)}
      </select></label>}
      {!selected.length && !!data.fields.length && <p>{t.pick}</p>}
      {data.fields.filter(field=>!active||active.fieldIds.includes(field.id)).map(field=>{
        const saved=selected.map(id=>assignments.get(id)?.[field.id]??[])
        const mixed=saved.some(item=>JSON.stringify(item)!==JSON.stringify(saved[0]))
        const value=values[field.id]??(mixed?[]:saved[0]??[])
        const update=(next:string[])=>{draft(true);setValues({...values,[field.id]:next})}
        return <div className="catalog-field" key={field.id}>
          <div className="catalog-line"><strong>{field.name}</strong>
            <small>{mixed&&!values[field.id]?t.mixed:t.types[field.kind]}</small>
            {!!selected.length&&field.kind!=='knowledge'&&<button type="button" onClick={()=>update([])}>{t.reset}</button>}
          </div>
          {!!selected.length && <ValueInput {...props} field={field} value={value} update={update}/>}
        </div>
      })}
      {!!selected.length&&!!data.fields.length&&<button type="button" className="primary" disabled={!dirty}
        onClick={()=>commit({op:'assign',recordIds:selected,values})}>{t.assign}</button>}
    </>}
  </>
}

function ValueInput({field,value,update,t,projects,records,data}:Props & {
  field:Field, value:string[],update:(values:string[])=>void
}) {
  const {kind,name}=field
  const single=(next:string)=>update(next?[next]:[])
  const first=value[0]??''
  if(kind==='knowledge') return <small>{t.pending}</small>
  if(kind==='multiline') return <textarea aria-label={name} maxLength={4096} value={first} onChange={e=>single(e.target.value)}/>
  if(kind==='dateRange') return <div className="catalog-line">
    {[t.start,t.end].map((label,i)=><input aria-label={name+' '+label} type="date" key={label} value={value[i]??''}
      onChange={e=>update(i===0?[e.target.value,value[1]??'']:[first,e.target.value])}/>)}
  </div>
  if(kind==='multiSelect')return <div>{field.options.map(item=><label key={item} className="catalog-tag">
    <input type="checkbox" checked={value.includes(item)} onChange={()=>update(toggle(value,item))}/>{item}
  </label>)}</div>
  if(kind==='file'||kind==='project'||kind==='singleSelect'||kind==='boolean'){
    const options=kind==='file'?records.filter(r=>r.kind==='file'&&r.state==='present').map(r=>({id:r.id,label:r.path.join(' / ')})):
      kind==='project'?[{id:data.projectId,label:t.project},...projects]:
      kind==='boolean'?[{id:'true',label:t.yes},{id:'false',label:t.no}]:field.options.map(id=>({id,label:id}))
    return <select aria-label={name} value={first} onChange={e=>single(e.target.value)}>
      <option value="">{t.none}</option>
      {first&&!options.some(o=>o.id===first)&&<option value={first} disabled>{t.missing}</option>}
      {options.map(item=><option key={item.id} value={item.id}>{item.label}</option>)}
    </select>
  }
  return <input aria-label={name} type={kind==='date'?'date':kind==='url'?'url':'text'}
    inputMode={['money','number','percent'].includes(kind)?'decimal':undefined}
    maxLength={kind==='url'?2048:512} value={first} onChange={e=>single(e.target.value)}/>
}
