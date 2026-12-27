import { useLayoutEffect, useRef, useState } from 'react'
import type { Transfer } from './useCanvasTransfer'
import { renameDraft, ruleState, type RenameForm, type RenameRule } from './batchRenameModel'
import './batchRename.css'

const pageSize = 100
const captions = {
  start:['起始编号','Start at'], pad:['补零位数','Digits'], prefix:['前缀','Prefix'], suffix:['后缀','Suffix'],
  template:['名称模板','Name template'], find:['查找文本','Find text'], replacement:['替换为','Replace with'],
}

export function BatchRename({ flow, form }: {flow:Transfer;form:RenameForm}) {
  const { zh, reading, applying, editBatch } = flow
  const { selected, custom, rule, files, route, page } = form
  const { proposed, sources, ready, conflicts, invalid, missingDates } = renameDraft(form)
  const { required, tooLong, missingPattern } = ruleState(rule)
  const pending = required && !form.evidence
  const locked = reading || applying
  const offset = page * pageSize
  const visible = files.slice(offset, offset + pageSize)
  const list = useRef<HTMLDivElement>(null)
  useLayoutEffect(() => { if (list.current) list.current.scrollTop = 0 }, [page])
  const patch = (change:Partial<RenameRule>) => editBatch({ rule:{ ...rule,...change } })
  const field = (key:keyof typeof captions) => {
    const numeric = key === 'start' || key === 'pad'
    return <label>{captions[key][zh ? 0 : 1]}
      <input type="text" className="hub-input" value={rule[key]} disabled={locked || (numeric && rule.sequence === 'off')}
        maxLength={numeric ? 10 : rule.regex && (key === 'find' || key === 'replacement') ? 256 : 128} inputMode={numeric ? 'numeric' : 'text'} onChange={e => patch({ [key]:e.target.value })}/>
    </label>
  }
  return <>
    <bdi title={'#' + route.folderId}>{flow.roots.path(route)}</bdi>
    <div className="hub-batch-rules">
      <label>{zh ? '编号位置' : 'Numbering'}
        <select className="hub-select" value={rule.sequence} disabled={locked}
          onChange={e => patch({sequence:e.target.value as RenameRule['sequence']})}>
          <option value="first">{zh ? '文件名前' : 'Before name'}</option>
          <option value="last">{zh ? '文件名后' : 'After name'}</option>
          <option value="off">{zh ? '不编号' : 'Off'}</option>
        </select></label>
      {field('start')}{field('pad')}{field('prefix')}{field('suffix')}
    </div>
    <details>
      <summary>{zh ? '文本替换与变量' : 'Replace text and use variables'}</summary>
      <div className="hub-batch-rules">
        {field('template')}{field('find')}{field('replacement')}
        <label>{zh ? '大小写' : 'Letter case'}<select className="hub-select" value={rule.casing} disabled={locked}
          onChange={e => patch({casing:e.target.value as RenameRule['casing']})}>
          <option value="keep">{zh ? '保持原样' : 'Keep'}</option>
          <option value="lower">{zh ? '小写' : 'Lowercase'}</option>
          <option value="upper">{zh ? '大写' : 'Uppercase'}</option>
        </select></label>
        <label><span><input type="checkbox" disabled={locked} checked={rule.trim}
          onChange={e => patch({trim:e.target.checked})} />{zh ? '清理空格' : 'Trim spaces'}</span></label>
      </div>
      <label className="hub-batch-regex"><input type="checkbox" checked={rule.regex} disabled={locked}
        onChange={e=>patch({regex:e.target.checked})}/>{zh?'使用正则表达式':'Use regular expression'}</label>
      {rule.regex && <small>{zh?'仅匹配不含扩展名的原名。替换可用 $1 或 ${name}，查找与替换各限 256 字节。' :
        'Match the name without the extension. Use $1 or ${name} in replacements. Limit 256 bytes each.'}</small>}
      <small>{zh ? '模板替代默认编号格式，保留扩展名。可用 {name} 原名、{number} 序号、{project} 项目、{date} 修改日期（UTC）、{拍摄日} JPEG 原始拍摄日期、{size} 字节数。' :
        'Templates replace the numbering format and keep the extension. Use {name}, {number}, {project}, {date} (modified, UTC) {capturedOn} (JPEG capture date) or {size} (bytes).'}</small>
    </details>
    <div className="hub-transfer-actions">
      <button className="hub-btn hub-btn--sm" type="button" disabled={locked || !visible.some(f=>!f.disabled)}
        onClick={() => editBatch({selected:new Set(visible.filter(f=>!f.disabled).map(f=>f.stableId))})}>
        {files.length > pageSize ? (zh ? '仅选本页' : 'Select this page only') : (zh ? '全选' : 'Select all')}</button>
      <button className="hub-btn hub-btn--sm" type="button" disabled={locked || !selected.size}
        onClick={() => editBatch({selected:new Set()})}>{zh ? '清空选择' : 'Clear selection'}</button>
      <span>{zh ? '已选' : 'Selected'} {selected.size}/100 · {zh ? '将改名' : 'Changes'} {sources.length}</span>
      {required && <button className="hub-btn" type="button" onClick={() => void flow.checkBatchRules()}
        disabled={locked || form.checking || !selected.size || tooLong || missingPattern}>
        {form.checking ? (zh?'核实中…':'Checking…') : zh?'核实规则':'Check rules'}</button>}
      <button className="hub-btn hub-btn--primary" type="button" onClick={() => void flow.previewBatch()} disabled={locked || !ready}>
        {zh ? '预演批量改名' : 'Preview batch rename'}</button>
    </div>
    {form.reselect && !selected.size && <span role="status">{zh ? '原选区缺少文件身份信息，请重新选择要改名的文件。' :
      'The previous selection could not be verified. Select the files to rename again.'}</span>}
    {tooLong && <span role="alert">{zh?'查找与替换各限 256 字节。':'Pattern and replacement must each be at most 256 bytes.'}</span>}
    {missingPattern && <span role="alert">{zh?'请输入正则表达式。':'Enter a regular expression.'}</span>}
    {missingDates.size > 0 && <span role="alert">{zh?'部分文件没有拍摄日，请取消勾选或移除拍摄日变量，再重新核实。' :
      'Some files have no capture date. Deselect them or remove the capture date variable and check again.'}</span>}
    {invalid && <span role="alert">{zh ? '起点为 0–999999999，补零位数为 1–10。' : 'Start at 0–999999999 with 1–10 digits.'}</span>}
    {conflicts.size > 0 && <span role="alert">{zh ? '请修正无效或重复的新名称。' : 'Fix invalid or duplicate new names.'}</span>}
    {custom.size > 0 && <div className="hub-transfer-actions">
      <small>{zh ? '手填名称优先，不随规则变化。' : 'Edited names override the rules.'}</small>
      <button className="hub-btn hub-btn--sm" type="button" disabled={locked} onClick={() => editBatch({custom:new Map()})}>
        {zh ? '恢复规则名称' : 'Reset edits'}</button>
    </div>}
    {!files.length ? <p>{zh ? '此目录没有可见文件。' : 'No visible files in this folder.'}</p> :
      <div className="hub-batch-table" ref={list}><table>
        <thead><tr><th>{zh ? '原名称' : 'Current name'}</th><th>{zh ? '新名称' : 'New name'}</th></tr></thead>
        <tbody>{visible.map(file => {
          const key = file.stableId
          const chosen = selected.has(key)
          return <tr key={key}><td><label>
            <input type="checkbox" checked={chosen} disabled={locked || file.disabled || (!chosen && selected.size >= 100)}
              onChange={() => {
                const next = new Set(selected)
                if (chosen) next.delete(key)
                else next.add(key)
                editBatch({selected:next})
              }} />
            <bdi>{file.name}</bdi></label></td>
            <td>{chosen && missingDates.has(key) ? <small>{zh?'缺少拍摄日':'No capture date'}</small>
              : chosen && pending && !custom.has(key) ? <small>{zh?'待核实规则':'Check rules first'}</small>
              : chosen ? <input className="hub-input" type="text" maxLength={255} disabled={locked || invalid}
              value={custom.get(key) ?? proposed.get(key) ?? ''} aria-label={(zh ? '新名称 · ' : 'New name · ') + file.name}
              aria-invalid={conflicts.has(key)} onChange={e => editBatch({custom:new Map(custom).set(key,e.target.value)})}/>
              : file.disabled && <small>{zh ? '无法核实或超出限制' : 'Unverified or outside limits'}</small>}</td>
          </tr>
        })}</tbody>
      </table></div>}
    {files.length > pageSize && <div className="hub-transfer-actions">
      <button className="hub-btn" disabled={locked || !page} onClick={() => editBatch({ page:page-1 })}>{zh?'上一页':'Previous'}</button>
      <span>{offset+1}–{offset+visible.length} / {files.length}</span>
      <button className="hub-btn" disabled={locked || offset+pageSize >= files.length} onClick={() => editBatch({ page:page+1 })}>{zh?'下一页':'Next'}</button>
    </div>}
  </>
}

export function BatchReview({flow}:{flow:Transfer}) {
  const [conflictsOnly, filter] = useState(false)
  const { plan, zh } = flow
  if (!plan) return null
  const parent = plan.items[0]!.destination
  return <>
    <bdi title={'#'+parent.folderId}>{flow.roots.path({...parent,relPath:parent.relPath.slice(0,-1)})}</bdi>
    <div className="hub-transfer-actions">
      {flow.renameForm && <button className="hub-btn" type="button" disabled={flow.applying || flow.reading}
        onClick={() => flow.editBatch({})}>{zh?'返回修改':'Back to edit'}</button>}
      {plan.items.some(i => i.conflict) && <label><input type="checkbox" checked={conflictsOnly}
        onChange={e => filter(e.target.checked)}/>{zh?'只看冲突':'Conflicts only'}</label>}
    </div>
    <div className="hub-batch-table"><table>
      <thead><tr><th>{zh?'原名称':'Current name'}</th><th>{zh?'新名称':'New name'}</th><th>{zh?'状态':'Status'}</th></tr></thead>
      <tbody>{plan.items.map((item,i) => {
        if (conflictsOnly && !item.conflict) return null
        const old = item.source!.relPath.at(-1)!
        return <tr key={i}><td><bdi>{plan.reverse?item.name:old}</bdi></td><td><bdi>{plan.reverse?old:item.name}</bdi></td>
          <td>{item.conflict ? <span role="alert">{zh?'目标同名占用':'Name occupied'}</span> :
            item.completed ? (zh?'已完成':'Done') : (zh?'待改名':'Ready')}
            <small> · {item.size.toLocaleString()} B</small></td></tr>
      })}</tbody>
    </table></div>
  </>
}
