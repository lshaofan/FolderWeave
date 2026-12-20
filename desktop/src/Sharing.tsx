import { useLayoutEffect, useRef, useState } from 'react'
import { sharing, validEditor, type SharingView } from './bridge/sharing'
import './styles/sharing.css'

type Props = {
  session: string
  cursor: string
  language: 'zh' | 'en'
  onChange: (view: SharingView | null) => void
  disabled?: boolean
  readOnly?: boolean
  epoch?: number
}

const copy = {
  zh: {
    editor: '编辑者', available: '只读 · 暂无编辑者', busy: '只读 · 编辑者', editing: '正在编辑',
    acquire: '申请编辑', release: '结束编辑', invalid: '请输入 1 至 40 个字符的编辑者名称',
    title: '共享编辑', unverified: '只读 · 未验证此位置的写入能力', checking: '正在核对写入权限…',
    failed: '无法确认写入权限，当前只读', refresh: '重新检查',
  },
  en: {
    editor: 'Editor name', available: 'Read only · No active editor', busy: 'Read only · Edited by', editing: 'Editing as',
    acquire: 'Request editing', release: 'Finish editing', invalid: 'Use 1 to 40 characters for the editor name.',
    title: 'Shared editing', unverified: 'Read only · Write access is unverified at this location', checking: 'Checking write access…',
    failed: 'Cannot verify write access. Read only.', refresh: 'Check again',
  },
}

export function Sharing({ session, cursor, language, onChange, epoch, disabled, readOnly }: Props) {
  const t = copy[language]
  const [view, setView] = useState<SharingView | null>(null)
  const [pending, setPending] = useState(true)
  const [name, setName] = useState('')
  const blocked = disabled || pending
  const ticket = useRef(0)
  const notify = useRef(onChange)
  useLayoutEffect(() => { notify.current = onChange })

  async function run(action: Parameters<typeof sharing>[2]) {
    const id = ++ticket.current
    setPending(true)
    notify.current(null)
    const next = await sharing(session, cursor, action).catch(() => null)
    if (id !== ticket.current) return
    setView(next)
    setPending(false)
    notify.current(next)
  }

  useLayoutEffect(() => {
    setName('')
    setView(null)
    void run({ type: 'status' })
    return () => { ticket.current++ }
  }, [session, cursor, epoch])

  if (view?.state === 'local') return null
  return <section className="sharing" aria-label={t.title}>
    {pending ? <p role="status">{t.checking}</p> :
      !view ? <p role="alert">{t.failed}</p> :
      view.state === 'unverified' && <p role="status">{t.unverified}</p>}
    {!pending && view?.state === 'available' && <>
      <p role="status">{t.available}</p>
      {!readOnly && <form onSubmit={event => {
        event.preventDefault()
        if (!blocked && validEditor(name)) void run({ type: 'acquire', editor: name.trim() })
      }}>
        <label>{t.editor}<input autoComplete="off" value={name} disabled={disabled}
          aria-invalid={!!name && !validEditor(name)} onChange={event => setName(event.currentTarget.value)} /></label>
        <button disabled={blocked || !validEditor(name)}>{t.acquire}</button>
        {name && !validEditor(name) && <p role="alert">{t.invalid}</p>}
      </form>}
    </>}
    {!pending && view?.state === 'busy' && <p role="status">{t.busy} <bdi>{view.editor}</bdi></p>}
    {!pending && view?.state === 'editing' && <>
      <p className="sharing-active" role="status">{t.editing} <bdi>{view.editor}</bdi></p>
      <button disabled={blocked} onClick={() => void run({ type: 'release', generation: view.generation })}>{t.release}</button>
    </>}
    <button disabled={blocked} onClick={() => void run({ type: 'status' })}>{t.refresh}</button>
  </section>
}
