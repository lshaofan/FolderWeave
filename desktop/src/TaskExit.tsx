import { useEffect, useRef, useState } from 'react'
import { errorCode } from './bridge/errors'
import { requestTasksExit, requestTasksQuit, requestWindowClose } from './bridge/tasks'

export function TaskExit({ session, language, onExpired }: {
  session: string; language: 'zh' | 'en'; onExpired: () => void
}) {
  const [open, setOpen] = useState(false)
  const [quit, setQuit] = useState<string>()
  const [busy, setBusy] = useState(false)
  const [failed, setFailed] = useState(false)
  const dialog = useRef<HTMLDialogElement>(null)
  const zh = language === 'zh'
  useEffect(() => {
    function show(event: Event) {
      setQuit(event instanceof CustomEvent && typeof event.detail === 'string' ? event.detail : undefined)
      setOpen(true)
      setFailed(false)
    }
    window.addEventListener('folderweave-tasks-quit-blocked', show)
    window.addEventListener('folderweave-tasks-close-blocked', show)
    return () => {
      window.removeEventListener('folderweave-tasks-quit-blocked', show)
      window.removeEventListener('folderweave-tasks-close-blocked', show)
    }
  }, [])
  useEffect(() => {
    const element = dialog.current
    if (open && element) {
      if (element.showModal) element.showModal()
      else element.open = true
      return () => element.close?.()
    }
  }, [open])
  async function close() {
    if (busy) return
    setBusy(true)
    try {
      if (quit) await requestTasksQuit(session, quit)
      else {
        await requestTasksExit(session, undefined, true)
        await requestWindowClose(session)
      }
      setOpen(false)
    } catch (error) {
      if (errorCode(error) === 'STALE_SESSION') onExpired()
      else { setFailed(true); setOpen(true) }
    } finally { setBusy(false) }
  }
  if (!open) return null
  return <dialog className="task-exit" ref={dialog} aria-labelledby="task-exit-title"
    onCancel={event => { event.preventDefault(); if (!busy) setOpen(false) }}>
    <h2 id="task-exit-title">{zh ? '仍有扫描任务' : 'Scans are still active'}</h2>
    <p>{quit
      ? (zh ? '退出织档将取消所有窗口的扫描，保留上次完成的结果。' : 'Quitting cancels scans in all windows and keeps the last complete results.')
      : zh ? '关闭窗口将取消本窗口的扫描，保留上次完成的结果。' : 'Closing this window cancels its scans and keeps the last complete results.'}</p>
    {failed && <p role="alert">{zh ? '关闭失败，请重试' : 'Could not close. Try again.'}</p>}
    <div>
      <button disabled={busy} onClick={close}>{quit ? (zh ? '取消任务并退出' : 'Cancel scans and quit') : zh ? '取消任务并关闭' : 'Cancel scans and close'}</button>
      <button className="primary" autoFocus disabled={busy} onClick={() => setOpen(false)}>{zh ? '继续运行' : 'Keep running'}</button>
    </div>
  </dialog>
}
