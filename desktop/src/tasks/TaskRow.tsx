import { useRef } from 'react'
import { ChevronDown, ChevronUp, FolderSearch, Pause, Play, RefreshCw, X } from 'lucide-react'
import type { ScanTask, TaskAction } from '../bridge/tasks'
import type { TaskWords } from './copy'

export function TaskRow({ task, words: t, number, disabled, control }: {
  task: ScanTask
  words: TaskWords
  number: Intl.NumberFormat
  disabled: boolean
  control: (action: TaskAction) => void
}) {
  const { status, scanned, remaining, filesPerSecond, priority, error } = task
  const active = status === 'queued' || status === 'running' || status === 'paused'
  const interrupted = status === 'failed' || status === 'cancelled'
  const action = interrupted ? 'retry' : status === 'paused' ? 'resume' : 'pause'
  const Icon = { retry: RefreshCw, resume: Play, pause: Pause }[action]
  const errors: Record<string, string> = t.taskErrors
  const row = useRef<HTMLLIElement>(null)
  return <li className="task-row" tabIndex={-1} ref={row}>
    <div className="task-identity">
      <FolderSearch/>
      <div><h2>{t.scan}</h2><p className="task-state" aria-live="polite" data-status={status}>{t[status]}</p></div>
    </div>
    <div className="task-progress">
      <div className="task-metrics">
        <span>{t.scanned(number.format(scanned))}</span>
        {status === 'running' && <span>{t.entriesPerSecond(number.format(filesPerSecond))}</span>}
      </div>
      {interrupted ? <>
        {status === 'failed' && <p className="task-error">{error && Object.hasOwn(errors, error) ? errors[error] : t.taskError}</p>}
        <p>{t.unchanged}</p>
      </> : <>
        {(remaining !== null || status === 'running') && <progress aria-label={t.scan}
          aria-valuenow={remaining === null ? undefined : status === 'completed' && scanned === 0 ? 1 : scanned}
          max={Math.max(1, scanned + (remaining ?? 0))}
          value={remaining === null ? undefined : status === 'completed' && scanned === 0 ? 1 : scanned}/>}
        <p>{remaining === null ? t.unknownRemaining : t.remaining(number.format(remaining))}</p>
      </>}
    </div>
    <div className="task-actions">
      <div className="task-priority">
        <span>{t[priority]}</span>
        {active && <>
          <button type="button" aria-label={t.raise} title={t.raise}
            aria-disabled={disabled || priority === 'high'}
            onClick={() => { if (!disabled && priority !== 'high') control('raise') }}><ChevronUp/></button>
          <button type="button" aria-label={t.lower} title={t.lower}
            aria-disabled={disabled || priority === 'low'}
            onClick={() => { if (!disabled && priority !== 'low') control('lower') }}><ChevronDown/></button>
        </>}
      </div>
      {(active || interrupted) && <div className="task-buttons">
        <button className="task-button" type="button" aria-disabled={disabled}
          onClick={() => { if (!disabled) control(action) }}><Icon/>{t[action]}</button>
        {active && <button className="task-button" type="button" aria-disabled={disabled} onClick={() => {
          if (disabled) return
          row.current?.focus()
          control('cancel')
        }}><X/>{t.cancel}</button>}
      </div>}
    </div>
  </li>
}
