import { useState } from 'react'
import type { ProjectGroup, ProjectSuggestion } from '../../bridge/hubVersions'
import type { VersionControls, VisibleFile } from './ProjectVersions'

export type Draft = { suggestion?: ProjectSuggestion; group?: ProjectGroup }
const labels = {
  name: ['主名相同', 'Same base name'], version: ['版本号', 'Version number'], date: ['日期', 'Date'],
  draft: ['初稿', 'Draft'], revision: ['修改稿', 'Revision'], final: ['最终稿', 'Final suffix'],
}
const explain = (s: ProjectSuggestion, zh: boolean) => s.reasons.map(k => labels[k]?.[zh ? 0 : 1]).join(zh ? '、' : ', ')

export function Suggestions({ suggestions, zh, files, readOnly, start, busy }: VersionControls & {
  suggestions: ProjectSuggestion[]; start: (s: ProjectSuggestion) => void
}) {
  const [ignored, setIgnored] = useState(new Set<ProjectSuggestion>())
  const active = suggestions.filter(s => !ignored.has(s))
  if (!suggestions.length) return null
  return <section className="version-list">
    <div className="hub-topbar">
      <h2>{zh ? '组版建议' : 'Suggested groups'} <span className="hub-badge">{active.length}</span></h2>
      {!!ignored.size && <button className="hub-btn hub-btn--sm" type="button" onClick={() => setIgnored(new Set())}>
        {zh ? '恢复已忽略建议' : 'Restore ignored suggestions'}</button>}
    </div>
    {active.map(s => <div key={s.members[0]} className="version-row">
      <div className="version-text">
        <strong>{s.name} · {s.members.length} {zh ? '份' : 'files'}</strong>
        <span>{explain(s, zh)}</span>
        <details><summary>{zh ? '查看候选文件' : 'Show files'}</summary>
          {s.members.map(id => <p key={id}>{files.get(id)?.label}</p>)}
        </details>
      </div>
      <div className="hub-topbar-actions">
        <button className="hub-btn hub-btn--sm hub-btn--ghost" type="button" disabled={busy}
          onClick={() => setIgnored(new Set(ignored).add(s))}>{zh ? '忽略建议' : 'Ignore'}</button>
        {!readOnly && <button className="hub-btn hub-btn--sm" type="button" disabled={busy} onClick={() => start(s)}>
          {zh ? '核对建议' : 'Review suggestion'}</button>}
      </div>
    </div>)}
  </section>
}

export function VersionPicker({ choices, draft, name, setName, zh, busy, submit, cancel }: VersionControls & {
  choices: VisibleFile[]; draft: Draft; name: string; setName: (name: string) => void; cancel: () => void
}) {
  const { suggestion, group } = draft
  const [checked, setChecked] = useState(() => new Set(suggestion?.members))
  const [query, setQuery] = useState('')
  const [limit, setLimit] = useState(80)
  const [onlyChecked, setOnlyChecked] = useState(false)
  const title = name.trim() || suggestion?.name || ''
  const max = 256 - (group?.members.length ?? 0)
  const valid = group ? checked.size > 0 : !!title && Array.from(title).length <= 80 && checked.size >= 2
  const matches = choices.filter(f => (!onlyChecked || checked.has(f.stableId)) && f.label.toLowerCase().includes(query.trim().toLowerCase()))
  const save = () => {
    if (busy || !valid || checked.size > max) return
    const members = [...checked]
    void submit(group ? { op: 'add', groupId: group.id, members } : { op: 'create', name: title, members })
  }
  return <section data-search-dirty={!!name || !!checked.size} className="version-list version-picker">
    <h2>{group ? (zh ? '追加成员' : 'Add members') : suggestion ? (zh ? '核对建议' : 'Review suggestion') : (zh ? '手动组版' : 'Group manually')}</h2>
    {suggestion && <p>{explain(suggestion, zh)}</p>}
    {!group && <label className="version-input">{zh ? '版本组名称' : 'Group name'}
      <input aria-label={zh ? '版本组名称' : 'Group name'} className="hub-input" value={name} disabled={busy}
        placeholder={suggestion?.name} onChange={e => setName(e.target.value)} />
    </label>}
    {Array.from(name.trim()).length > 80 && <p role="alert">{zh ? '名称最多 80 个字。' : 'Use at most 80 characters.'}</p>}
    <div className="hub-topbar">
      <input className="hub-input" type="search" aria-label={zh ? '查找文件' : 'Find files'} value={query}
        placeholder={zh ? '查找文件或目录' : 'Search files or folders'}
        onChange={e => { setQuery(e.target.value); setLimit(80) }} />
      <label className="version-check"><input type="checkbox" checked={onlyChecked}
        onChange={e => setOnlyChecked(e.target.checked)} />{zh ? '只看已选' : 'Selected only'}</label>
    </div>
    <div className="version-choices">
      {!matches.length && <p>{zh ? '没有匹配文件' : 'No matching files'}</p>}
      {matches.slice(0, limit).map(file => <label className="version-check" key={file.stableId}>
        <input aria-label={file.label} type="checkbox" checked={checked.has(file.stableId)}
          disabled={busy || (checked.size >= max && !checked.has(file.stableId))}
          onChange={e => {
            const next = new Set(checked)
            if (e.target.checked) next.add(file.stableId)
            else next.delete(file.stableId)
            setChecked(next)
          }} />
        <FileInfo file={file} zh={zh} />
      </label>)}
      {limit < matches.length && <button className="hub-btn" type="button" onClick={() => setLimit(limit + 80)}>
        {zh ? '显示更多' : 'Show more'}</button>}
    </div>
    <footer className="hub-topbar">
      <span>{zh ? '已选 ' + checked.size + ' 份' : checked.size + ' selected'}
        {!group && checked.size < 2 && (zh ? ' · 至少 2 份' : ' · Choose at least 2')}
        {checked.size === max && (zh ? ' · 已达上限' : ' · Limit reached')}</span>
      <div className="hub-topbar-actions">
        <button type="button" className="hub-btn" disabled={busy} onClick={cancel}>{zh ? '取消' : 'Cancel'}</button>
        <button type="button" className="hub-btn hub-btn--primary" disabled={busy || !valid} onClick={save}>
          {group ? (zh ? '确认追加' : 'Confirm addition') : (zh ? '确认组版' : 'Create group')}</button>
      </div>
    </footer>
  </section>
}

export function FileInfo({ file, zh }: { file: VisibleFile; zh: boolean }) {
  return <span className="version-file">
    <span className="version-text"><strong>{file.relPath.at(-1)}</strong>
      <span title={file.label}>{file.directory}</span></span>
    <span className="version-date">{file.modifiedMs == null ? (zh ? '修改时间未知' : 'Unknown date')
      : new Date(file.modifiedMs).toLocaleString(zh ? 'zh-CN' : 'en', { dateStyle: 'medium', timeStyle: 'short' })}</span>
  </span>
}
