import { useEffect, useRef, useState } from 'react'
import { CopyPlus, Eye, FolderSymlink, ArrowLeft } from 'lucide-react'
import { previewIdentity, applyIdentity, type Preview, type Choice } from './bridge/identity'
import { errorCode } from './bridge/errors'
import type { FolderPage } from './bridge/folder'

const copy = {
  zh: {
    title: '发现相同项目身份', back: '关闭文件夹', loading: '正在核对项目…',
    fork: '创建独立副本', relocate: '确认迁址', readOnly: '临时只读',
    independent: '保留历史和画布，原项目不变。文件和文件夹引用需重新确认。',
    moved: '原项目已移到这里时，将本机登记改为这个文件夹。',
    temporary: '仅查看这份资料。关闭后丢弃临时索引。',
    unavailable: '当前无法安全更改身份。请先关闭其他窗口中的副本，或选择临时只读。',
    confirm: '将此文件夹设为原项目的新位置？', yes: '使用新位置', cancel: '取消',
    recovery: '上次操作未完成', resume: '继续恢复', busy: '正在处理…', retry: '重新核对',
    failed: '无法确认当前项目状态。请重新核对或关闭后再打开。', space: '空间不足，释放磁盘空间后再试。',
  },
  en: {
    title: 'This project ID is already in use', back: 'Close folder', loading: 'Checking project…',
    fork: 'Create independent copy', relocate: 'Confirm move', readOnly: 'View read-only',
    independent: 'Keep history and canvases. File and folder links need review. The original stays unchanged.',
    moved: 'If you moved the original here, update its location on this Mac or PC.',
    temporary: 'View this copy and discard its temporary index when you close it.',
    unavailable: 'The project ID cannot be changed safely. Close other copies or open read-only.',
    confirm: 'Use this folder as the new location of the original project?', yes: 'Use new location', cancel: 'Cancel',
    recovery: 'Previous operation incomplete', resume: 'Resume recovery', busy: 'Working…', retry: 'Check again',
    failed: 'Could not verify the project. Check again or reopen the folder.', space: 'Free up disk space and try again.',
  },
}
type Props = {
  session: string; page: FolderPage; language: keyof typeof copy; onClose: () => void
  onResolved: (page: FolderPage) => void; onBusy: (busy: boolean) => void; onExpired: () => void
}
export function ProjectIdentity({ session, page, language, onClose, onResolved, onBusy, onExpired }: Props) {
  const t = copy[language]
  const [preview, setPreview] = useState<Preview>()
  const [error, setError] = useState<'failed' | 'space'>()
  const [retry, setRetry] = useState(0)
  const [confirm, setConfirm] = useState(false)
  const [saving, setSaving] = useState(false)
  const pending = useRef(false)
  const { cursor } = page
  const title = useRef<HTMLHeadingElement>(null)
  const relocate = useRef<HTMLButtonElement>(null)
  useEffect(() => {
    let live = true
    title.current?.focus()
    void previewIdentity(session, cursor).then(view => {
      if (live) setPreview(view)
    }).catch(reason => {
      if (!live) return
      if (errorCode(reason) === 'STALE_SESSION') onExpired()
      else setError('failed')
    })
    return () => { live = false }
  }, [session, cursor, retry, onExpired])

  async function apply(action: Choice) {
    if (!preview || pending.current) return
    pending.current = true
    setSaving(true)
    onBusy(true)
    try {
      const next = await applyIdentity(session, page, preview.token, action)
      onResolved(next)
    } catch (reason) {
      if (errorCode(reason) === 'STALE_SESSION') onExpired()
      else setError(errorCode(reason) === 'INSUFFICIENT_SPACE' ? 'space' : 'failed')
      setPreview(undefined)
      setConfirm(false)
    } finally {
      pending.current = false
      setSaving(false)
      onBusy(false)
    }
  }
  function cancel() {
    setConfirm(false)
    requestAnimationFrame(() => relocate.current?.focus())
  }
  return <section className="identity-page" aria-labelledby="identity-title" onKeyDown={event => {
    if (event.key === 'Escape' && !saving && !event.nativeEvent.isComposing) {
      if (confirm) cancel()
      else onClose()
    }
  }}>
    <div className="identity-body">
      <button disabled={saving} onClick={onClose}><ArrowLeft/>{t.back}</button>
      <h2 ref={title} tabIndex={-1} id="identity-title">{preview?.recovery ? t.recovery : t.title}</h2>
      <p><bdi>{page.breadcrumbs[0]}</bdi>{preview && <> · <bdi>{preview.project.topic}</bdi></>}</p>
      {error ? <div role="alert">{t[error]}<button onClick={() => { setError(undefined); setRetry(n => n + 1) }}>{t.retry}</button></div>
        : !preview ? <p role="status">{t.loading}</p> : confirm ?
          <div className="identity-confirm">
            <p>{t.confirm}</p>
            <button disabled={saving} autoFocus onClick={cancel}>{t.cancel}</button>
            <button className="primary" disabled={saving} onClick={() => apply('relocate')}>{t.yes}</button>
          </div> : <>
            {preview.canFork && <div><CopyPlus/><p>{t.independent}</p>
              <button disabled={saving} className="primary" onClick={() => apply('fork')}>{preview.recovery ? t.resume : t.fork}</button></div>}
            {preview.canRelocate && <div><FolderSymlink/><p>{t.moved}</p>
              <button ref={relocate} disabled={saving} onClick={() => setConfirm(true)}>{t.relocate}</button></div>}
            {!preview.canFork && !preview.canRelocate && <p>{t.unavailable}</p>}
            <div><Eye/><p>{t.temporary}</p><button disabled={saving} onClick={() => apply('readOnly')}>{t.readOnly}</button></div>
          </>}
      {saving && <p role="status">{t.busy}</p>}
    </div>
  </section>
}
