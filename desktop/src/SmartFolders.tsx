import { useEffect, useRef, useState } from 'react'
import { FolderSearch, FolderPlus, Pencil, RefreshCw, Trash2 } from 'lucide-react'
import { readSmart, type SmartEdit, type SmartView } from './bridge/smart'
import { errorCode } from './bridge/errors'
import './styles/smart.css'

const copy = {
  zh: {
    title: '智能文件夹', new: '保存为智能文件夹', edit: '编辑智能文件夹', update: '更新条件', remove: '移除智能文件夹',
    name: '文件夹名称', save: '保存', cancel: '取消', confirm: '确认移除', removeNote: '仅移除保存的查询，保留原件。',
    loading: '正在读取智能文件夹…', saving: '正在保存…', retry: '重新读取', changed: '查询已在其他窗口更新，请重新选择。',
    failed: '无法读取智能文件夹', write: '保存失败，请重试', duplicate: '此名称已存在', invalid: '请输入 1 至 64 个字符的名称',
    syntax: '请先修正查询条件', readOnly: '只读', full: '智能文件夹已达容量上限', free: '临时查询', reset: '还原条件',
  },
  en: {
    title: 'Smart folders', new: 'Save as smart folder', edit: 'Edit smart folder', update: 'Update filters', remove: 'Remove smart folder',
    name: 'Folder name', save: 'Save', cancel: 'Cancel', confirm: 'Remove', removeNote: 'Only the saved query will be removed.',
    loading: 'Loading smart folders…', saving: 'Saving…', retry: 'Reload', changed: 'Saved queries changed in another window. Select again.',
    failed: 'Could not load smart folders', write: 'Could not save. Try again.', duplicate: 'Name already in use', invalid: 'Enter a name of 1–64 characters',
    syntax: 'Correct the query first', readOnly: 'Read only', full: 'Smart folder storage is full', free: 'Unsaved search', reset: 'Reset filters',
  },
}
type Message = keyof typeof copy.zh
type Props = {
  initialId?:string
  session: string; language: keyof typeof copy; query: string; disabled: boolean
  onSelect: (query: string) => void; onExpired: () => void; onEditing: (value:boolean) => void
}
export function SmartFolders({ initialId, session, language, query, disabled, onSelect, onExpired, onEditing }: Props) {
  const t = copy[language]
  const [view, setView] = useState<SmartView>()
  const [id, setId] = useState(initialId??'')
  const [mode, setMode] = useState<SmartEdit['action']>()
  const [name, setName] = useState('')
  const [problem, setProblem] = useState<Message>()
  const [saving, setSaving] = useState(false)
  const [refresh, setRefresh] = useState(0)
  const current = view?.folders.find(folder => folder.id === id)
  const picker = useRef<HTMLSelectElement>(null)
  const composing = useRef(false)
  const locked = useRef(false)
  const remote = useRef(false)
  const active = useRef(false)
  const live = useRef(false)
  const editing = useRef(onEditing)
  editing.current = onEditing

  function changeMode(next?: SmartEdit['action']) {
    composing.current = false
    active.current = !!next
    editing.current(!!next)
    setMode(next)
    setName(next === 'update' ? current?.name ?? '' : '')
    setProblem(undefined)
    if (!next) requestAnimationFrame(() => picker.current?.focus())
  }

  useEffect(() => {
    live.current = true
    const changed = () => {
      if (locked.current || active.current) {
        remote.current = true
        setProblem('changed')
        return
      }
      setView(undefined)
      setId('')
      setRefresh(n => n + 1)
    }
    window.addEventListener('folderweave-smart', changed)
    return () => {
      live.current = false
      window.removeEventListener('folderweave-smart', changed)
      if (active.current) editing.current(false)
    }
  }, [session])

  useEffect(() => {
    let valid = true
    void readSmart(session).then(data => {
      if (!valid) return
      setView(data)
      setProblem(undefined)
    }).catch(reason => {
      if (!valid) return
      if (errorCode(reason) === 'STALE_SESSION') onExpired()
      else setProblem('failed')
    })
    return () => { valid = false }
  }, [session, refresh, onExpired])

  function reload() {
    remote.current = false
    changeMode()
    setId('')
    setView(undefined)
    setRefresh(n => n + 1)
  }

  async function apply(edit: SmartEdit) {
    if (locked.current || !view?.canEdit || remote.current) return
    locked.current = true
    setSaving(true)
    try {
      const next = await readSmart(session, { revision: view.revision, edit })
      if (!live.current) return
      if (remote.current) { reload(); return }
      setView(next)
      setId(edit.action === 'create'
        ? next.folders.find(item => !view.folders.some(old => old.id === item.id))?.id ?? ''
        : edit.action === 'update' ? edit.id : '')
      changeMode()
    } catch (reason) {
      if (!live.current) return
      switch (errorCode(reason)) {
        case 'STALE_SESSION': onExpired(); break
        case 'STALE_REVISION': case 'READ_ONLY': remote.current = true; setProblem('changed'); break
        case 'DUPLICATE_NAME': setProblem('duplicate'); break
        case 'INVALID_NAME': setProblem('invalid'); break
        case 'INVALID_QUERY': case 'INVALID_REGEX': setProblem('syntax'); break
        case 'CATALOG_LIMIT': setProblem('full'); break
        default: setProblem('write')
      }
    } finally {
      locked.current = false
      if (live.current) setSaving(false)
    }
  }

  const cancel = () => remote.current ? reload() : changeMode()
  const trimmed = name.trim()
  const valid = !!trimmed && Array.from(trimmed).length <= 64 && !/[\p{Cc}\p{Cs}]/u.test(trimmed)
  const modified = current && current.query !== query
  return <div className="smart-bar" aria-label={t.title} role="group" onKeyDown={event => {
    if (event.nativeEvent.isComposing || composing.current) {
      if (event.key === 'Enter') event.preventDefault()
      return
    }
    if (event.key === 'Escape' && mode) {
      event.stopPropagation()
      if (!saving) cancel()
    }
  }}>
    <FolderSearch size={17} aria-hidden="true"/>
    {!view ? !problem && <span role="status">{t.loading}</span> : !mode ? <>
      <select aria-label={t.title} ref={picker} value={id} disabled={disabled} onChange={event => {
        const selected = view.folders.find(item => item.id === event.target.value)
        setId(selected?.id ?? '')
        onSelect(selected?.query ?? '')
      }}>
        <option value="">{view.folders.length ? t.free : t.title}</option>
        {view.folders.map(item => <option key={item.id} value={item.id}>{item.name}</option>)}
      </select>
      {modified && <button disabled={disabled} onClick={() => onSelect(current.query)}>{t.reset}</button>}
      {view.canEdit ? <>
        {current && <>
          <button disabled={disabled || !query.trim()} onClick={() => changeMode('update')}><Pencil/>{modified ? t.update : t.edit}</button>
          <button aria-label={t.remove} title={t.remove} disabled={disabled} onClick={() => changeMode('remove')}><Trash2/></button>
        </>}
        <button className="smart-add" disabled={disabled || !query.trim()} onClick={() => changeMode('create')}><FolderPlus/>{t.new}</button>
      </> : <span>{t.readOnly}</span>}
    </> : <form onSubmit={event => {
      event.preventDefault()
      if (composing.current) return
      if (mode === 'remove') void apply({action:mode,id})
      else if (valid && query.trim()) void apply(mode === 'update'
        ? {action:mode,id,name:trimmed,query} : {action:mode,name:trimmed,query})
    }}>
      {mode === 'remove' ? <><strong><bdi>{current?.name}</bdi></strong><span>{t.removeNote}</span></> :
        <input aria-label={t.name} placeholder={t.name} autoFocus autoComplete="off" value={name}
          onCompositionStart={() => { composing.current = true }} onCompositionEnd={() => { composing.current = false }}
          disabled={saving || problem === 'changed'} aria-invalid={!!name && !valid}
          onChange={event => { setName(event.target.value); setProblem(undefined) }}/>}
      <button type="button" disabled={saving} autoFocus={mode === 'remove'} onClick={cancel}>{t.cancel}</button>
      <button type="submit" className={mode === 'remove' ? 'smart-remove' : 'primary'}
        disabled={saving || problem === 'changed' || (mode !== 'remove' && !valid)}>
        {saving ? t.saving : mode === 'remove' ? t.confirm : t.save}
      </button>
      {name && !valid && <span role="alert">{t.invalid}</span>}
    </form>}
    {problem && <span role="alert">{t[problem]}
      {(problem === 'failed' || problem === 'changed') && <button disabled={saving} onClick={reload}><RefreshCw/>{t.retry}</button>}
    </span>}
  </div>
}
