import { useEffect, useRef, useState } from 'react'
import { Plus, SlidersHorizontal, X } from 'lucide-react'
import { errorCode } from './bridge/errors'
import { getRules, saveRules, type IgnoreView, type Rule, type Scope } from './bridge/ignore'
import type { FolderPage } from './bridge/folder'
import './styles/ignore.css'

type Props = {
  session: string
  cursor: string
  language: 'zh' | 'en'
  busy: boolean
  onBusy: (busy: boolean) => void
  onChanged: (page: FolderPage) => void
  onExpired: () => void
  onDirty?: (dirty: boolean) => void
}

const copy = {
  zh: {
    title: '忽略规则', scope: '应用范围', global: '当前工作空间全部项目', project: '当前项目',
    follow: '遵循 .gitignore', add: '添加规则', remove: '移除规则', empty: '暂无自定义规则',
    name: '文件名', extension: '扩展名', directory: '目录名', kind: '匹配类型', value: '匹配值',
    allow: '允许写入项目根目录的 .folderweaveignore', save: '保存规则', cancel: '取消', close: '关闭',
    missing: '保存首个主题后可设置项目规则', private: '规则仅保存在本机', blocked: '项目或规则文件无法识别，已禁止写入',
    readOnly: '当前无法写入规则', pending: '正在读取规则…', saving: '正在保存规则…', reload: '重新读取',
    failed: '无法读写规则，请检查存储后重试', stale: '规则已变化，请复制草稿后重新读取',
    invalid: '请填写不重复的单个名称，扩展名不带点，不支持路径或通配符',
    offline: '目录已变化或设备已断开，请重新打开文件夹',
  },
  en: {
    title: 'Ignore rules', scope: 'Apply to', global: 'All projects in this workspace', project: 'This project',
    follow: 'Follow .gitignore', add: 'Add rule', remove: 'Remove rule', empty: 'No custom rules',
    name: 'File name', extension: 'Extension', directory: 'Directory name', kind: 'Match type', value: 'Match value',
    allow: 'Allow writing .folderweaveignore in the project root', save: 'Save rules', cancel: 'Cancel', close: 'Close',
    missing: 'Save the first topic to enable project rules.', private: 'Rules stay on this device.', blocked: 'Unrecognized project or rules file. Writing is disabled.',
    readOnly: 'Rules cannot be changed here.', pending: 'Loading rules…', saving: 'Saving rules…', reload: 'Reload rules',
    failed: 'Cannot read or save rules. Check storage and try again.', stale: 'Rules have changed. Copy your draft before reloading.',
    invalid: 'Enter unique names without paths or wildcards. Omit the dot for extensions.',
    offline: 'The folder changed or the drive disconnected. Reopen the folder.',
  },
}

function failureOf(code: unknown) {
  switch (code) {
    case 'STALE_REVISION': case 'RULES_CHANGED': case 'ALLOW_FILE_REQUIRED': return 'stale'
    case 'READ_ONLY': return 'readOnly'
    case 'STALE_PAGE': case 'VOLUME_OFFLINE': case 'ACCESS_DENIED': return 'offline'
    case 'INVALID_RULES': return 'invalid'
    default: return 'failed'
  }
}

export function IgnoreRules({ session, cursor, language, busy, onExpired, onBusy, onChanged, onDirty }: Props) {
  const t = copy[language]
  const [open, setOpen] = useState(false)
  const [pending, setPending] = useState<'pending' | 'saving' | null>(null)
  const [error, setError] = useState<ReturnType<typeof failureOf> | null>(null)
  const [needsReload, setNeedsReload] = useState(false)
  const [view, setView] = useState<IgnoreView>()
  const [scope, setScope] = useState<Scope>('global')
  const [rules, setRules] = useState<Rule[]>([])
  const [follow, setFollow] = useState(true)
  const [allow, setAllow] = useState(false)
  const active = useRef(false)
  const trigger = useRef<HTMLButtonElement>(null)
  const live = useRef(true)
  useEffect(() => {
    live.current = true
    return () => { live.current = false }
  }, [])
  function differs(next: Rule[], git: boolean) {
    if (!view) return false
    const saved = view[scope]
    return git !== view.followGit || next.length !== saved.length ||
      next.some((rule, i) => rule.kind !== saved[i]?.kind || rule.value !== saved[i]?.value)
  }
  const dirty = differs(rules, follow)
  const file = scope === 'project' && view?.projectState === 'project'
  const message = scope === 'global' ? (view?.globalWritable ? null : 'readOnly') : view?.projectState
  const writable = !!view && (message === null || message === 'project' || message === 'private')
  const locked = busy || pending !== null

  function change(next: Rule[], git = follow) {
    setRules(next)
    setFollow(git)
    const changed = differs(next, git)
    if (dirty !== changed) onDirty?.(changed)
    if (!needsReload) setError(null)
  }

  function close() {
    if (locked) return
    setOpen(false)
    setNeedsReload(false)
    setView(undefined)
    setAllow(false)
    setError(null)
    onDirty?.(false)
    trigger.current?.focus()
  }

  async function request(save: boolean) {
    if (active.current || locked) return
    if (save && (!view || !writable || !dirty || needsReload || (file && !allow))) return
    if (save && rules.some(({ kind, value }, i) =>
      !value || value !== value.trim() || new TextEncoder().encode(value).length > 255 ||
      /[\p{Cc}\p{Cs}\\/:*?]/u.test(value) || value === '.' || value === '..' || (kind === 'extension' && value.includes('.')) ||
      rules.slice(0, i).some(rule => rule.kind === kind && rule.value === value))) {
      setError('invalid')
      return
    }
    active.current = true
    setPending(save ? 'saving' : 'pending')
    onBusy(true)
    setOpen(true)
    setError(null)
    try {
      if (save && view) {
        const page = await saveRules(session, cursor, {
          version: 1, scope, revision: view.revision, rules, followGit: follow, allowFile: file && allow,
        })
        if (!live.current) return
        onDirty?.(false)
        setOpen(false)
        setView(undefined)
        onChanged(page)
      } else {
        const result = await getRules(session, cursor)
        if (!live.current) return
        setView(result)
        setRules(result[scope])
        setFollow(result.followGit)
        setAllow(false)
        setNeedsReload(false)
        if (dirty) onDirty?.(false)
      }
    } catch (reason) {
      if (!live.current) return
      const code = errorCode(reason)
      if (code === 'STALE_SESSION') onExpired()
      else {
        const failure = !save && code === 'INVALID_RULES' ? 'failed' : failureOf(code)
        if (failure === 'stale') setNeedsReload(true)
        setError(failure)
      }
    } finally {
      active.current = false
      if (live.current) { setPending(null); onBusy(false) }
    }
  }

  return <div className="ignore-rules" data-open={open} onKeyDown={e => {
    if (open && e.key === 'Escape' && !e.nativeEvent.isComposing) { e.stopPropagation(); close() }
  }}>
    <button ref={trigger} aria-expanded={open} disabled={locked} onClick={() => open ? close() : request(false)}>
      <SlidersHorizontal aria-hidden />{t.title}
    </button>
    {open && <div className="ignore-editor" role="group" aria-label={t.title} aria-busy={!!pending}>
      {view && <>
        <div className="ignore-line">
          <select aria-label={t.scope} value={scope} disabled={locked || dirty || needsReload} onChange={e => {
            const next = e.target.value as Scope
            setScope(next); setRules(view[next]); setAllow(false); setError(null)
          }}>
            <option value="global">{t.global}</option>
            <option value="project">{t.project}</option>
          </select>
          {scope === 'global' && <label><input type="checkbox" checked={follow} disabled={locked || !writable}
            onChange={e => change(rules, e.target.checked)} />{t.follow}</label>}
          {message && message !== 'project' && <span>{t[message]}</span>}
        </div>
        {rules.map((rule, i) => {
          function update(next: Rule) { change(rules.map((old, index) => i === index ? next : old)) }
          return <div key={i} className="ignore-row">
            <select aria-label={t.kind + ' ' + (i + 1)} value={rule.kind} disabled={locked || !writable}
              onChange={e => update({ kind: e.target.value as Rule['kind'], value: rule.value })}>
              <option value="name">{t.name}</option>
              <option value="extension">{t.extension}</option>
              <option value="directory">{t.directory}</option>
            </select>
            <input aria-label={t.value + ' ' + (i + 1)} value={rule.value} maxLength={255} disabled={locked} readOnly={!writable}
              onChange={e => update({ ...rule, value: e.target.value })} />
            {writable && <button aria-label={t.remove + ' ' + (i + 1)} disabled={locked}
              onClick={() => change(rules.filter((_, index) => i !== index))}><X aria-hidden /></button>}
          </div>
        })}
        {!rules.length && writable && <span>{t.empty}</span>}
        {file && <label><input type="checkbox" checked={allow} disabled={locked} onChange={e => setAllow(e.target.checked)} />{t.allow}</label>}
      </>}
      {pending && <span role="status">{t[pending]}</span>}
      {error && <span role="alert">{t[error]}</span>}
      <div className="ignore-line">
        {writable && <>
          <button disabled={locked || rules.length >= 128} onClick={() => change([...rules, { kind: 'name', value: '' }])}>
            <Plus aria-hidden />{t.add}
          </button>
          <button className="primary" disabled={locked || !dirty || (file && !allow) || needsReload} onClick={() => request(true)}>{t.save}</button>
        </>}
        {error && error !== 'offline' && <button disabled={locked} onClick={() => request(false)}>{t.reload}</button>}
        <button disabled={locked} onClick={close}>{dirty ? t.cancel : t.close}</button>
      </div>
    </div>}
  </div>
}
