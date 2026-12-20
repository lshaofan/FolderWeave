import { errorCode } from './bridge/errors'
import { useEffect, useRef, useState } from 'react'
import { Check, ChevronDown, Layers, Plus } from 'lucide-react'
import { changeWorkspace, type SpaceChange, type Workspace } from './bridge/workspace'
import { navigateList } from './keyboard'
import './styles/workspace.css'

const labels = {
  zh: {
    title: '工作空间', create: '新建工作空间', name: '空间名称', confirm: '创建并切换',
    cancel: '取消', duplicate: '已有同名工作空间', invalid: '请输入 1 至 64 个字符的名称',
    draftPending: '请先在其他窗口保存或取消草稿',
    error: '无法保存，请重试', mode: '访问模式', readOnly: '完全只读', organize: '资料整理', manage:'完整管理',
  },
  en: {
    title: 'Workspaces', create: 'New workspace', name: 'Workspace name', confirm: 'Create and switch',
    cancel: 'Cancel', duplicate: 'This workspace name already exists', invalid: 'Use 1 to 64 characters',
    draftPending: 'Save or cancel drafts in other windows first.',
    error: 'Could not save. Try again.', mode: 'Access mode', readOnly: 'Read only', organize: 'Organize', manage:'Full management',
  },
}

export function WorkspacePicker({ allowManage, workspace, onChange, language, restoreFocus, disabled, disabledReason }: {
  restoreFocus: boolean
  allowManage?: boolean
  workspace: Workspace
  onChange: (next: Workspace | null) => void
  language: keyof typeof labels
  disabled?: boolean
  disabledReason?: string
}) {
  const [open, setOpen] = useState(false)
  const [name, setName] = useState<string | null>(null)
  const [error, setError] = useState('')
  const [changing, setChanging] = useState(false)
  const busy = changing || disabled
  const group = useRef<HTMLDivElement>(null)
  const button = useRef<HTMLButtonElement>(null)
  const returning = useRef(false)
  const composing = useRef(false)
  function dismiss() {
    setOpen(false)
    button.current?.focus()
  }
  const t = labels[language]
  const names = new Set(workspace.spaces.map(space => space.name))
  let defaultLabel = 'Default workspace'
  for (let n = 1; names.has(defaultLabel); n++) defaultLabel = 'Default workspace (' + n + ')'
  const spaces = workspace.spaces.map((space, index) =>
    language === 'en' && index === 0 && space.name === '默认工作空间'
      ? { ...space, name: defaultLabel } : space)
  const active = spaces.find(s => s.id === workspace.activeId)

  useEffect(() => {
    if (!open || busy) return
    function outside(event: PointerEvent) {
      if (!group.current?.contains(event.target as Node)) setOpen(false)
    }
    document.addEventListener('pointerdown', outside)
    return () => document.removeEventListener('pointerdown', outside)
  }, [open, busy])

  async function apply(change: SpaceChange) {
    if (busy) return
    if ('name' in change && (!change.name || [...change.name].length > 64)) {
      setError(t.invalid)
      return
    }
    setChanging(true)
    try {
      const next = await changeWorkspace(workspace.session, change)
      setOpen(false)
      onChange(next)
    } catch (reason) {
      const code = errorCode(reason)
      if (code === 'STALE_SESSION') onChange(null)
      else setError(code === 'DUPLICATE_NAME' ? t.duplicate : code === 'INVALID_NAME' ? t.invalid : code === 'DRAFT_PENDING' ? t.draftPending : t.error)
    } finally {
      setChanging(false)
    }
  }

  return <div className="spaces" ref={group} onKeyDown={event => {
    if (open && name === null && !busy) navigateList(event, '.space-panel button')
    if (event.key === 'Escape' && !busy && !event.nativeEvent.isComposing) {
      dismiss()
    }
  }} onBlur={event => {
    if (event.relatedTarget && !group.current?.contains(event.relatedTarget) && !busy) setOpen(false)
  }}>
    <button autoFocus={restoreFocus} ref={button} className="space-trigger" aria-expanded={open} disabled={busy} title={disabledReason}
      onClick={() => { setOpen(!open); setName(null); setError('') }}>
      <Layers /><span title={active?.name}>{active?.name}</span><ChevronDown />
    </button>
    {open && <section className="space-panel" aria-label={t.title} aria-busy={busy}>
      {name === null ? <>
        <h2>{t.title}</h2>
        <div className="space-list">
          {spaces.map(s => <button key={s.id} disabled={busy}
            aria-pressed={workspace.activeId === s.id}
            onClick={() => s.id === workspace.activeId ? dismiss() : void apply({ id: s.id })}>
            <span title={s.name}>{s.name}</span>{workspace.activeId === s.id && <Check />}
          </button>)}
        </div>
        <button autoFocus={returning.current} disabled={busy} onClick={() => { returning.current = false; composing.current = false; setName(''); setError('') }}><Plus />{t.create}</button>
        <h2>{t.mode}</h2>
        {(['organize', 'readOnly', 'manage'] as const).filter(mode=>mode!=='manage'||allowManage).map(mode => <button key={mode}
          disabled={busy} aria-pressed={mode === workspace.mode}
          onClick={() => mode === workspace.mode ? dismiss() : void apply({mode})}>
          {t[mode]}{workspace.mode === mode && <Check />}
        </button>)}
      </> : <form onSubmit={event => {
        event.preventDefault()
        if (composing.current) return
        void apply({name: name.trim()})
      }}>
        <label htmlFor="new-space">{t.name}</label>
        <input onCompositionStart={() => { composing.current = true }} onCompositionEnd={() => { composing.current = false }}
          onKeyDown={e => { if (e.key === 'Enter' && e.nativeEvent.isComposing) e.preventDefault() }}
          id="new-space" autoFocus autoComplete="off" disabled={busy} value={name}
          onChange={event => {setName(event.target.value); setError('')}} />
        <div>
          <button type="button" disabled={busy} onClick={() => { returning.current = true; setName(null); setError('') }}>{t.cancel}</button>
          <button className="primary" disabled={busy}>{t.confirm}</button>
        </div>
      </form>}
      {error && <p role="alert">{error}</p>}
    </section>}
    <small className="mode">{t[workspace.mode]}</small>
  </div>
}
