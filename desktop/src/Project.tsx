import { useEffect, useId, useRef, useState } from 'react'
import { Plus } from 'lucide-react'
import { getProject, saveProject, type ProjectView } from './bridge/project'
import { errorCode } from './bridge/errors'

const copy = {
  zh: {
    topic: '主题', create: '新建主题', name: '主题名称', save: '保存主题', cancel: '取消',
    cancelled: '主题未保存',
    project: '当前文件夹的 .folderweave 目录', private: '本机私有存储',
    location: '保存位置', privateOnly: '仅保存在本机', reading: '正在读取项目…', saving: '正在保存主题…',
    INVALID_TOPIC: '主题名称须为 1 至 80 个字符，且不能包含控制字符',
    saveFailed: '无法保存主题，请重新读取项目再试', readFailed: '无法读取项目信息，请重试',
    retry: '重新读取项目', unavailable: '此文件夹当前无法保存主题',
    STORAGE_CHANGED: '保存位置已变化，请重新读取并确认', ALREADY_EXISTS: '已有项目，请重新读取',
    READ_ONLY: '此文件夹当前为只读，无法保存主题', INVALID_PROJECT: '无法读取项目记录，请检查存储',
    NEWER_FORMAT: '此项目由较新版本创建，请更新织档后打开',
    STALE_PAGE: '当前目录已变化，请刷新目录', VOLUME_OFFLINE: '文件夹已移动或设备已断开，请重新选择',
    staleDraft: '目录已变化。草稿仍在，请先复制主题名称，再重新打开文件夹。',
    offlineDraft: '文件夹已移动或设备已断开。草稿仍在，请先复制主题名称，再重新打开文件夹。',
    ACCESS_DENIED: '没有访问权限，请检查系统设置',
    IDENTITY_CHANGED: '无法确认目录身份，已暂停保存。请重新读取项目。',
  },
  en: {
    topic: 'Topic', create: 'New topic', name: 'Topic name', save: 'Save topic', cancel: 'Cancel',
    cancelled: 'Topic was not saved.',
    project: '.folderweave in this folder', private: 'Private storage on this device',
    location: 'Save location', privateOnly: 'Save on this device only', reading: 'Reading project…', saving: 'Saving topic…',
    INVALID_TOPIC: 'Use 1 to 80 characters without control characters.',
    saveFailed: 'Could not save the topic. Reload the project and try again.', readFailed: 'Could not read the project. Try again.',
    retry: 'Reload project', unavailable: 'Topics cannot be saved in this folder right now.',
    STORAGE_CHANGED: 'The save location changed. Reload the project and confirm the location.',
    ALREADY_EXISTS: 'A project already exists. Reload it to see the saved topic.',
    READ_ONLY: 'This folder is read only. Saving a topic is unavailable.',
    INVALID_PROJECT: 'Cannot read the project record. Check its storage.',
    NEWER_FORMAT: 'Update FolderWeave to open this newer project format.',
    STALE_PAGE: 'The folder changed. Refresh the folder listing.', VOLUME_OFFLINE: 'Folder moved or drive disconnected. Select it again.',
    staleDraft: 'The folder changed. Copy your topic name before reopening the folder.',
    offlineDraft: 'The folder moved or the drive disconnected. Copy your topic name before reopening the folder.',
    ACCESS_DENIED: 'Access denied. Check system permissions.',
    IDENTITY_CHANGED: 'Cannot verify the folder’s identity. Reload the project before saving.',
  },
}
const invalidCharacter = /[\p{Cc}\p{Cs}]/u
type Failure = ReturnType<typeof projectFailure>

function projectFailure(code: unknown, fallback: 'readFailed' | 'saveFailed') {
  switch (code) {
    case 'INVALID_TOPIC': case 'STORAGE_CHANGED': case 'ALREADY_EXISTS': case 'READ_ONLY':
    case 'INVALID_PROJECT': case 'NEWER_FORMAT': case 'STALE_PAGE': case 'VOLUME_OFFLINE': case 'ACCESS_DENIED':
    case 'IDENTITY_CHANGED': return code
    default: return fallback
  }
}

export function Project({ session, cursor, language, browsing, onExpired, saving, onSavingChange, onDirty, epoch, generation }: {
  generation?: string
  session: string
  cursor: string
  language: keyof typeof copy
  browsing: boolean
  onExpired: () => void
  saving: boolean
  onSavingChange: (saving: boolean) => void
  onDirty?: (dirty: boolean) => void
  epoch?: number
}) {
  const t = copy[language]
  const nameId = useId()
  const [view, setView] = useState<ProjectView | null>(null)
  const [draft, setDraft] = useState<string | null>(null)
  const [privateOnly, setPrivateOnly] = useState(false)
  const [cancelled, setCancelled] = useState(false)
  const [failure, setFailure] = useState<Failure | null>(null)
  const [attempt, setAttempt] = useState(0)
  const pending = useRef(false)
  const writeGeneration = useRef(0)
  const live = useRef(false)
  const composing = useRef(false)
  const returning = useRef(false)
  const focusTopic = useRef(false)
  const form = useRef<HTMLFormElement>(null)
  const input = useRef<HTMLInputElement>(null)
  const blocked = failure !== null && failure !== 'INVALID_TOPIC'
  const copyDraft = draft !== null && (failure === 'STALE_PAGE' || failure === 'VOLUME_OFFLINE')
  const failureMessage = copyDraft ? t[failure === 'STALE_PAGE' ? 'staleDraft' : 'offlineDraft'] : failure && t[failure]
  const canSave = view?.canSave && !view.project && !blocked && !browsing
  const selectPrivate = view?.storage === 'project' && privateOnly
  const canRetry = failure === 'readFailed' || failure === 'saveFailed' || failure === 'STORAGE_CHANGED' ||
    failure === 'ALREADY_EXISTS' || failure === 'INVALID_PROJECT' || failure === 'READ_ONLY' || failure === 'ACCESS_DENIED' ||
    failure === 'IDENTITY_CHANGED' ||
    (draft !== null && view && !view.project && !view.canSave)

  useEffect(() => {
    let active = true
    live.current = true
    const startedDuringSave = pending.current
    const generation = writeGeneration.current
    const current = () => active && !startedDuringSave && generation === writeGeneration.current
    getProject(session, cursor).then(next => {
      if (!current()) return
      setView(next)
      setFailure(previous => previous === 'INVALID_TOPIC' ? previous : null)
    }).catch(reason => {
      if (!current()) return
      const code = errorCode(reason)
      if (code === 'STALE_SESSION') onExpired()
      else setFailure(projectFailure(code, 'readFailed'))
    })
    return () => { active = false; live.current = false }
  }, [session, cursor, attempt, onExpired, epoch])

  useEffect(() => {
    if (copyDraft) {
      input.current?.focus()
      input.current?.select()
    }
  }, [copyDraft])

  async function submit() {
    if (!view || !canSave || draft === null || pending.current || composing.current) return
    const topic = draft.replace(/^\p{White_Space}+|\p{White_Space}+$/gu, '')
    if (!topic || [...topic].length > 80 || invalidCharacter.test(draft)) {
      setFailure('INVALID_TOPIC')
      return
    }
    pending.current = true
    writeGeneration.current++
    setFailure(null)
    onSavingChange(true)
    try {
      const next = await saveProject(session, cursor, topic, view.storage, selectPrivate, generation)
      if (!live.current) return
      focusTopic.current = form.current?.contains(document.activeElement) ?? false
      setView(next)
      setDraft(null)
      onDirty?.(false)
    } catch (reason) {
      if (!live.current) return
      const code = errorCode(reason)
      if (code === 'STALE_SESSION') onExpired()
      else setFailure(projectFailure(code, 'saveFailed'))
    } finally {
      pending.current = false
      if (live.current) onSavingChange(false)
    }
  }

  function cancel() {
    if (pending.current || composing.current) return
    returning.current = true
    setCancelled(draft !== null && draft.length > 0)
    if (!blocked) setFailure(null)
    setDraft(null)
    onDirty?.(false)
  }

  return <section className="project-strip" aria-label={t.topic}>
    {!view && !failure && <p role="status">{t.reading}</p>}
    {view?.project && <div className="project-topic">
      <span>{t.topic}</span><strong dir="auto" tabIndex={-1} ref={node => {
        if (node && focusTopic.current) { node.focus(); focusTopic.current = false }
      }}>{view.project.topic}</strong>
    </div>}
    {view && !view.project && !view.canSave && !failure && <p role="status">{t.unavailable}</p>}
    {!!view?.canSave && !view.project && !blocked && draft === null && <button
      autoFocus={returning.current} disabled={browsing} onClick={() => {
      returning.current = false
      composing.current = false
      setCancelled(false)
      setPrivateOnly(false)
      setDraft('')
      onDirty?.(true)
    }}><Plus aria-hidden />{t.create}</button>}
    {draft !== null && <form ref={form} onSubmit={event => { event.preventDefault(); void submit() }} onKeyDown={event => {
      if (event.nativeEvent.isComposing) return
      if (event.key === 'Escape' && !composing.current) { event.preventDefault(); cancel() }
    }}>
      <label htmlFor={nameId}>{t.name}</label>
      <div className="topic-edit">
        <input ref={input} id={nameId} autoFocus autoComplete="off" readOnly={saving} value={draft}
          aria-invalid={failure === 'INVALID_TOPIC'}
          aria-describedby={failure === 'INVALID_TOPIC' || copyDraft ? nameId + '-error' : undefined}
          onCompositionStart={() => { composing.current = true }} onCompositionEnd={() => { composing.current = false }}
          onPaste={event => {
            if (invalidCharacter.test(event.clipboardData.getData('text/plain'))) {
              event.preventDefault()
              if (!blocked) setFailure('INVALID_TOPIC')
            }
          }}
          onChange={event => { setDraft(event.currentTarget.value); if (!blocked) setFailure(null) }} />
        <button type="button" aria-disabled={saving} onClick={cancel}>{t.cancel}</button>
        <button className="primary" aria-disabled={saving || !canSave}>{t.save}</button>
      </div>
      {view && !blocked && !view.project && <div className="topic-storage">
        {view.storage === 'project' && <label>
          <input type="checkbox" checked={privateOnly} disabled={saving || !canSave}
            onChange={event => setPrivateOnly(event.currentTarget.checked)} />{t.privateOnly}
        </label>}
        <p className="project-location" aria-live="polite">{t.location} · <span>{t[selectPrivate ? 'private' : view.storage]}</span></p>
      </div>}
      {saving && <p role="status">{t.saving}</p>}
    </form>}
    {cancelled && <p className="project-location" role="status">{t.cancelled}</p>}
    {failureMessage && <p id={nameId + '-error'} role="alert">{failureMessage}</p>}
    {canRetry && <button disabled={browsing} onClick={() => {
      input.current?.focus()
      setView(null)
      setFailure(null)
      setAttempt(value => value + 1)
    }}>{t.retry}</button>}
  </section>
}
