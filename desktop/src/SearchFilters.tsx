import { useState } from 'react'

const labels = {
  zh: { include:'包含',exclude:'排除',word:'排除词',ext:'扩展名', type:'类型', size:'大小', modified:'修改日期 (UTC)', attr:'自定义属性', tag:'标签', status:'状态', project:'项目', regex:'正则表达式',
    any:'不限', file:'文件', folder:'文件夹', present:'可用', notStarted:'未开始', inProgress:'进行中', paused:'暂停', completed:'已完成', cancelled:'已取消', archived:'已归档', hint:'空格分词，! 排除，双引号保留空格' },
  en: { include:'Include',exclude:'Exclude',word:'Excluded term',ext:'Extension', type:'Type', size:'Size', modified:'Modified (UTC)', attr:'Custom property', tag:'Tag', status:'Status', project:'Project', regex:'Regular expression',
    any:'Any', file:'File', folder:'Folder', present:'Present', notStarted:'Not started', inProgress:'In progress', paused:'Paused', completed:'Completed', cancelled:'Cancelled', archived:'Archived', hint:'Separate terms with spaces, exclude with ! and quote phrases' },
}
const examples = {ext:'pdf',type:'',size:'>=2MB',modified:'2026-01-01..2026-01-31',attr:'',tag:'',status:'',project:'',regex:'^Q[1-4]'}
type Field = keyof typeof examples

type FilterToken = { field:Field|'word', value:string, start:number, end:number }

// 保留原文中的词序及手写引用，仅替换用户正在编辑的那一段。
function tokens(query:string, excluded:boolean) {
  const found:FilterToken[]=[]
  for (const match of query.matchAll(/(?:[^"\s]|"(?:\\.|[^"\\])*"?)+/gu)) {
    if(match[0].startsWith('!')!==excluded)continue
    const raw=match[0].slice(excluded?1:0)
    const key=raw.slice(0,raw.indexOf(':')).toLowerCase()
    const field=raw.includes(':')&&Object.hasOwn(examples,key)?key as Field:'word'
    if(!excluded&&field==='word')continue
    const encoded=field==='word'?raw:raw.slice(field.length+1)
    const value=encoded.startsWith('"')
      ?encoded.slice(1).replace(/"$/,'').replace(/\\(["\\])/g,'$1'):encoded
    found.push({field,value,start:match.index,end:match.index+match[0].length})
  }
  return found
}

export function SearchFilters({query,language,update}:{query:string,language:keyof typeof labels,update:(query:string)=>void}) {
  const t=labels[language]
  const [excluded,setExcluded]=useState(false)
  const conditions=tokens(query,excluded)
  const fields:(Field|'word')[]=Object.keys(examples) as Field[]
  if(excluded)fields.push('word')
  return <div className="search-filters">
    <div className="filter-logic">
      <button aria-pressed={!excluded} onClick={()=>setExcluded(false)}>{t.include}</button>
      <button aria-pressed={excluded} onClick={()=>setExcluded(true)}>{t.exclude}</button>
      <small>{t.hint}</small>
    </div>
    {fields.flatMap(field=>{
      const items=conditions.filter(item=>item.field===field)
      if(!items.length)items.push({field,value:'',start:query.length,end:query.length})
      return items.map(({value,start,end},index)=>{
        function change(input:string) {
          const token=field==='regex'||/[\s"\\]/u.test(input)||(field==='word'&&/[:!]/.test(input))
            ?JSON.stringify(input):input
          const prefix=(excluded?'!':'')+(field==='word'?'':field+':')
          const next=[query.slice(0,start).trimEnd(),input?prefix+token:'',query.slice(end).trimStart()].filter(Boolean).join(' ')
          if(next.length<=1024)update(next)
        }
        const options=field==='type'?['file','folder'] as const:field==='status'
          ?['present','notStarted','inProgress','paused','completed','cancelled','archived'] as const:null
        return <label key={field+index}>{t[field]}{index?' '+(index+1):''}
          {options?<select value={value} onChange={event=>change(event.target.value)}>
            <option value="">{t.any}</option>
            {value&&!options.some(item=>item===value)&&<option value={value}>{value}</option>}
            {options.map(item=><option key={item} value={item}>{t[item]}</option>)}
          </select>:<input value={value} placeholder={field==='word'?'':field==='attr'?(language==='zh'?'字段名=值':'Field=value'):examples[field]} spellCheck={false} onChange={event=>change(event.target.value)}/>}
        </label>
      })
    })}
  </div>
}

export function Highlight({value,ranges=[]}:{value:string,ranges?:number[][]}) {
  if (!ranges.length) return value
  const chars=Array.from(value)
  const parts=[]
  let cursor=0
  for (const [start,end] of ranges) {
    if(start===undefined||end===undefined||start<cursor||end<=start||end>chars.length)continue
    parts.push(chars.slice(cursor,start).join(''),<mark key={start}>{chars.slice(start,end).join('')}</mark>)
    cursor=end
  }
  return <>{parts}{chars.slice(cursor).join('')}</>
}
