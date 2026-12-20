import { useEffect, useRef } from 'react'
import { ArrowLeft, FolderSearch, RefreshCw } from 'lucide-react'
import { controlTask, setTaskMode, startScan } from './bridge/tasks'
import { taskCopy, type TaskLanguage } from './tasks/copy'
import { TaskRow } from './tasks/TaskRow'
import { useTasks } from './tasks/useTasks'
import './styles/tasks.css'

type TaskPageProps = {
  session: string
  cursor?: string
  folderLabel?: string
  language: TaskLanguage
  onClose: () => void
  onExpired: () => void
}

const modes = ['economy', 'balanced', 'performance'] as const

export function TaskPage(props: TaskPageProps) {
  return <Tasks key={JSON.stringify([props.session, props.cursor])} {...props}/>
}

function Tasks({ session, cursor, folderLabel, language, onClose, onExpired }: TaskPageProps) {
  const t = taskCopy[language]
  const back = useRef<HTMLButtonElement>(null)
  const { view, failure, busy, reload, perform } = useTasks(session, cursor, onExpired)
  const number = new Intl.NumberFormat(language, { maximumFractionDigits: 1 })
  const limits = [view?.lowBattery && t.lowBattery, view?.lowDisk && t.lowDisk].filter(Boolean)
  const scanning = view?.tasks.some(task => ['queued', 'running', 'paused'].includes(task.status))

  useEffect(() => { back.current?.focus() }, [])

  return <section className="task-page" aria-label={t.title}>
    <header className="task-header">
      <button type="button" ref={back} aria-label={t.back} title={t.back} onClick={onClose}><ArrowLeft/></button>
      <h1>{t.title}</h1>
      {folderLabel && <p className="task-folder" title={folderLabel}>{folderLabel}</p>}
      {cursor && <button type="button" className="task-button task-start" disabled={!view || busy || scanning}
        onClick={() => void perform(() => startScan(session, cursor))}><FolderSearch/>{t.start}</button>}
    </header>
    {failure && <div className="task-message task-feedback" role={failure === 'changed' ? 'status' : 'alert'}>{t[failure]}
      {failure === 'readFailed' && <button type="button" onClick={() => void reload()}><RefreshCw/>{t.refresh}</button>}
    </div>}
    {busy && <p className="task-announcement" role="status">{t.working}</p>}
    {view ? <>
      <div className="task-toolbar">
        <label>{t.resource}
          <select disabled={busy} value={view.mode} onChange={event => {
            const mode = modes.find(option => option === event.currentTarget.value)
            if (mode) void perform(() => setTaskMode(session, cursor, mode))
          }}>
            {modes.map(mode => <option key={mode} value={mode}>{t[mode]}</option>)}
          </select>
        </label>
        <div className="task-policy" aria-live="polite">
          <span>{t.concurrency(number.format(view.concurrency), view.concurrency)}</span>
          {!!limits.length && <p className="task-pressure">
            <span>{t.effectiveMode(t[view.effectiveMode])}</span>
            <span>{limits.join(t.separator)}</span>
          </p>}
        </div>
      </div>
      <div className="task-body">
        {view.tasks.length ? <ul className="task-list" aria-label={t.title}>
          {view.tasks.map(task => <TaskRow key={task.id} task={task} words={t} number={number}
            disabled={busy || !cursor}
            control={action => { if (cursor) void perform(() => controlTask(session, cursor, task, action)) }}/>)}
        </ul> : <p className="task-message">{cursor ? t.empty : t.noFolder}</p>}
      </div>
    </> : !failure && <p className="task-message" role="status">{t.loading}</p>}
  </section>
}
