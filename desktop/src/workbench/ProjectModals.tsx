import { useEffect, useId, useRef, useState } from 'react'
import { Calendar, ChevronRight, Folder, FolderOpen, Layers, Tag, User, Users, X } from 'lucide-react'
import type {
  HubFolderTemplate,
  HubParentPick,
  HubProjectCreateInput,
  HubProjectType,
  HubStage,
} from '../bridge/hub'

function extractErrorMessage(err: unknown, language: 'zh' | 'en'): string {
  const isZh = language === 'zh'
  let code = ''
  let message = ''
  if (typeof err === 'string') {
    code = err
    message = err
  } else if (err && typeof err === 'object') {
    const rec = err as Record<string, unknown>
    if (typeof rec.code === 'string') code = rec.code
    if (typeof rec.message === 'string') message = rec.message
  }
  const upper = `${code} ${message}`.toUpperCase()
  if (upper.includes('TARGET_EXISTS')) {
    return isZh
      ? '目标位置已存在同名文件夹（TARGET_EXISTS），请修改名称或更换父目录。'
      : 'A folder with the same name already exists (TARGET_EXISTS).'
  }
  if (upper.includes('INVALID_FOLDER_NAME') || upper.includes('INVALID_NAME') || upper.includes('BAD_NAME')) {
    return isZh
      ? '文件夹名称包含非法字符或路径分隔符，请修改后重试。'
      : 'Folder name contains invalid characters.'
  }
  if (upper.includes('INVALID_PARENT_TOKEN')) {
    return isZh
      ? '父目录选择已失效，请重新点击「选择…」选择父目录。'
      : 'Parent folder selection expired. Please re-select the parent folder.'
  }
  if (upper.includes('READ_ONLY')) {
    return isZh
      ? '当前处于完全只读模式，无法创建或修改数据。'
      : 'Read-only mode prevents creating or modifying data.'
  }
  if (upper.includes('PERMISSION') || upper.includes('DENIED')) {
    return isZh
      ? '没有目标目录的写入权限，请选择其他目录。'
      : 'Permission denied for the selected parent folder.'
  }
  if (message) return message
  if (code) return code
  return isZh ? '操作未能完成，请稍后重试。' : 'Operation failed. Please try again.'
}

// ============================================================================
// 1. 新建项目页
// ============================================================================

export type NewProjectPageProps = {
  previewing: boolean
  open: boolean
  stages: HubStage[]
  projectTypes: HubProjectType[]
  busy?: boolean
  language?: 'zh' | 'en'
  onClose: () => void
  onTemplate?: () => void
  onSubmit: (input: HubProjectCreateInput) => Promise<void>
}

export function NewProjectPage({
  previewing,
  open,
  stages,
  projectTypes,
  busy = false,
  language = 'zh',
  onClose,
  onTemplate,
  onSubmit,
}: NewProjectPageProps) {
  const isZh = language === 'zh'
  const titleId = useId()
  const nameInputRef = useRef<HTMLInputElement | null>(null)
  const prevOpenRef = useRef(false)

  const defaultStageId = stages[0]?.id ?? 'stage-plan'
  const defaultTypeName = projectTypes[0]?.name ?? '日常工作'

  const [name, setName] = useState('')
  const [notes, setNotes] = useState('')
  const [department, setDepartment] = useState('')
  const [location, setLocation] = useState('')
  const [code, setCode] = useState('')
  const [projectType, setProjectType] = useState(defaultTypeName)
  const [stageId, setStageId] = useState(defaultStageId)
  const [ownerName, setOwnerName] = useState('')
  const [participantsText, setParticipantsText] = useState('')
  const [dueDate, setDueDate] = useState('')
  const [submitting, setSubmitting] = useState(false)
  const [error, setError] = useState<string | null>(null)

  useEffect(() => {
    if (!open) {
      prevOpenRef.current = false
      return
    }
    if (prevOpenRef.current) return
    prevOpenRef.current = true
    setName('')
    setNotes('')
    setDepartment('')
    setLocation('')
    setCode('')
    setProjectType(projectTypes[0]?.name ?? '日常工作')
    setStageId(stages[0]?.id ?? 'stage-plan')
    setOwnerName('')
    setParticipantsText('')
    setDueDate('')
    setError(null)
    setSubmitting(false)
  }, [open, projectTypes, stages])

  const templateButton = useRef<HTMLButtonElement>(null)
  const returning = useRef(false)
  useEffect(() => {
    if (!open) { returning.current = false; return }
    if (previewing) { returning.current = true; return }
    const target = returning.current ? templateButton : nameInputRef
    target.current?.focus()
  }, [open, previewing])

  if (!open || previewing) return null

  const handleSubmit = async () => {
    const trimmedName = name.trim()
    if (!trimmedName || submitting || busy) return
    setSubmitting(true)
    setError(null)
    try {
      const participants = participantsText
        .split(/[,，、;\s]+/)
        .map(s => s.trim())
        .filter(Boolean)

      const payload: HubProjectCreateInput = {
        name: trimmedName,
        notes: notes.trim(),
        department: department.trim(),
        ...(location.trim() && { location: location.trim() }),
        code: code.trim(),
        projectType,
        stageId,
        dueDate: dueDate || null,
        ...(ownerName.trim() ? { ownerName: ownerName.trim() } : {}),
        ...(participants.length > 0 ? { participants } : {}),
      }
      await onSubmit(payload)
      onClose()
    } catch (err) {
      setError(extractErrorMessage(err, language))
    } finally {
      setSubmitting(false)
    }
  }

  return (
    <main className="hub-main-frame hub-create-page">
      <div className="hub-modal" role="region"
        aria-labelledby={titleId}
        onKeyDown={e => {
          if (e.key === 'Escape' && !submitting && !busy && !e.nativeEvent.isComposing) {
            e.preventDefault()
            onClose()
          }
          if ((e.metaKey || e.ctrlKey) && e.key === 'Enter') {
            e.preventDefault()
            void handleSubmit()
          }
        }}
      >
        <header className="hub-modal-header">
          <div className="hub-modal-crumb" id={titleId}>
            <span>{isZh ? '织档' : 'FolderWeave'}</span>
            <ChevronRight size={14} />
            <span style={{ color: 'var(--text)' }}>{isZh ? '新建项目' : 'New Project'}</span>
          </div>
          <button
            type="button"
            className="hub-btn hub-btn--ghost hub-btn--sm hub-btn--icon"
            aria-label={isZh ? '关闭' : 'Close'}
            disabled={submitting}
            onClick={onClose}
          >
            <X />
          </button>
        </header>

        <div className="hub-modal-body">
          <input
            ref={nameInputRef}
            type="text"
            className="hub-modal-title-input"
            value={name}
            disabled={submitting || busy}
            placeholder={isZh ? '项目名称' : 'Project name'}
            aria-label={isZh ? '项目名称' : 'Project name'}
            onChange={e => setName(e.target.value)}
          />

          <textarea
            className="hub-modal-notes-input"
            value={notes}
            disabled={submitting || busy}
            placeholder={isZh ? '添加备注…' : 'Add notes…'}
            aria-label={isZh ? '项目备注' : 'Project notes'}
            onChange={e => setNotes(e.target.value)}
          />

          <div className="hub-modal-2col">
            <label className="hub-field-label">
              <span>{isZh ? '对接部门' : 'Department'}</span>
              <input
                type="text"
                className="hub-input"
                value={department}
                disabled={submitting || busy}
                placeholder={isZh ? '例如：研发中心 / 甲方办' : 'e.g. Engineering'}
                onChange={e => setDepartment(e.target.value)}
              />
            </label>
            <label className="hub-field-label">
              <span>{isZh ? '项目编号' : 'Project Code'}</span>
              <input
                type="text"
                className="hub-input hub-num"
                value={code}
                disabled={submitting || busy}
                placeholder={isZh ? '例如：FW-2026-01' : 'e.g. PRJ-2026-01'}
                onChange={e => setCode(e.target.value)}
              />
            </label>
          </div>

          <label className="hub-field-label">
            <span>{isZh ? '地点' : 'Location'}</span>
            <input className="hub-input" value={location} maxLength={512} disabled={submitting || busy}
              placeholder={isZh ? '省 / 市 / 区县' : 'Province / City / District'}
              onChange={e => setLocation(e.target.value)} />
          </label>
          <div className="hub-pill-row">
            <label className="hub-pill-control" title={isZh ? '项目类型' : 'Project type'}>
              <Tag size={13} />
              <span>{isZh ? '项目类型' : 'Type'}</span>
              <select
                value={projectType}
                disabled={submitting || busy}
                onChange={e => setProjectType(e.target.value)}
              >
                {projectTypes.map(pt => (
                  <option key={pt.id} value={pt.name}>
                    {pt.name}
                  </option>
                ))}
                {!projectTypes.some(pt => pt.name === projectType) && (
                  <option value={projectType}>{projectType}</option>
                )}
              </select>
            </label>

            <label className="hub-pill-control" title={isZh ? '阶段' : 'Stage'}>
              <Layers size={13} />
              <span>{isZh ? '阶段' : 'Stage'}</span>
              <select
                value={stageId}
                disabled={submitting || busy}
                onChange={e => setStageId(e.target.value)}
              >
                {stages.map(st => (
                  <option key={st.id} value={st.id}>
                    {st.name}
                  </option>
                ))}
              </select>
            </label>

            <label className="hub-pill-control" title={isZh ? '按姓名记录成员角色。可在项目列表中另选通讯录负责人。' : 'Records a member role by name. Select the project owner from Contacts in the project list.'}>
              <User size={13} />
              <span>{isZh ? '负责成员' : 'Lead member'}</span>
              <input
                type="text"
                value={ownerName}
                disabled={submitting || busy}
                placeholder={isZh ? '姓名' : 'Name'}
                onChange={e => setOwnerName(e.target.value)}
              />
            </label>

            <label className="hub-pill-control" title={isZh ? '参与人（逗号分隔）' : 'Participants'}>
              <Users size={13} />
              <span>{isZh ? '参与人' : 'Members'}</span>
              <input
                type="text"
                value={participantsText}
                disabled={submitting || busy}
                placeholder={isZh ? '多人用逗号隔开' : 'Comma separated'}
                onChange={e => setParticipantsText(e.target.value)}
              />
            </label>

            <label className="hub-pill-control" title={isZh ? '截止日期' : 'Due date'}>
              <Calendar size={13} />
              <span>{isZh ? '截止日期' : 'Due'}</span>
              <input
                type="date"
                className="hub-num"
                value={dueDate}
                disabled={submitting || busy}
                onChange={e => setDueDate(e.target.value)}
              />
            </label>
          </div>

          {error && (
            <div className="hub-modal-error" role="alert">
              {error}
            </div>
          )}
        </div>

        <footer className="hub-modal-footer">
          {onTemplate && <button ref={templateButton} type="button" className="hub-btn hub-btn--ghost" style={{ marginInlineEnd: 'auto' }}
            disabled={submitting || busy} onClick={onTemplate}>
            {isZh ? '从模板新建' : 'Create from template'}
          </button>}
          <button
            type="button"
            className="hub-btn"
            disabled={submitting}
            onClick={onClose}
          >
            {isZh ? '取消' : 'Cancel'}
          </button>
          <button
            type="button"
            className="hub-btn hub-btn--primary"
            disabled={!name.trim() || submitting || busy}
            onClick={() => void handleSubmit()}
          >
            <span>
              {submitting
                ? (isZh ? '创建中…' : 'Creating…')
                : (isZh ? '创建项目 ⌘↵' : 'Create Project ⌘↵')}
            </span>
          </button>
        </footer>
      </div>
    </main>
  )
}

// ============================================================================
// 2. 新建项目文件夹弹窗
// ============================================================================

export type CreateProjectFolderModalProps = {
  open: boolean
  projectName: string
  folderTemplates: HubFolderTemplate[]
  busy?: boolean
  language?: 'zh' | 'en'
  onClose: () => void
  onPickParent: () => Promise<HubParentPick | null>
  onSubmit: (parentToken: string, folderName: string, subfolders: string[]) => Promise<void>
}

export function CreateProjectFolderModal({
  open,
  projectName,
  folderTemplates,
  busy = false,
  language = 'zh',
  onClose,
  onPickParent,
  onSubmit,
}: CreateProjectFolderModalProps) {
  const isZh = language === 'zh'
  const titleId = useId()
  const folderNameRef = useRef<HTMLInputElement | null>(null)
  const prevOpenRef = useRef(false)

  const [parentPick, setParentPick] = useState<HubParentPick | null>(null)
  const [folderName, setFolderName] = useState(projectName)
  const [templateId, setTemplateId] = useState<string>(folderTemplates[0]?.id ?? '')
  const [picking, setPicking] = useState(false)
  const [submitting, setSubmitting] = useState(false)
  const [error, setError] = useState<string | null>(null)

  useEffect(() => {
    if (!open) {
      prevOpenRef.current = false
      return
    }
    if (prevOpenRef.current) return
    prevOpenRef.current = true
    setParentPick(null)
    setFolderName(projectName)
    setTemplateId(folderTemplates[0]?.id ?? '')
    setError(null)
    setSubmitting(false)
  }, [open, projectName, folderTemplates])

  useEffect(() => {
    if (!open) return
    const raf = window.requestAnimationFrame(() => {
      folderNameRef.current?.focus()
    })
    return () => window.cancelAnimationFrame(raf)
  }, [open])

  useEffect(() => {
    if (!open) return
    const handleKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape' && !submitting) {
        e.preventDefault()
        onClose()
      }
    }
    window.addEventListener('keydown', handleKey)
    return () => window.removeEventListener('keydown', handleKey)
  }, [open, onClose, submitting])

  if (!open) return null

  const selectedTemplate = folderTemplates.find(t => t.id === templateId) ?? null
  const subfolders = selectedTemplate ? selectedTemplate.folders : []

  const handlePickParent = async () => {
    if (picking || submitting || busy) return
    setPicking(true)
    setError(null)
    try {
      const picked = await onPickParent()
      if (picked) {
        setParentPick(picked)
      }
    } catch (err) {
      setError(extractErrorMessage(err, language))
    } finally {
      setPicking(false)
    }
  }

  const handleSubmit = async () => {
    const trimmed = folderName.trim()
    if (!parentPick || !trimmed || submitting || busy) return
    setSubmitting(true)
    setError(null)
    try {
      await onSubmit(parentPick.token, trimmed, subfolders)
      onClose()
    } catch (err) {
      setError(extractErrorMessage(err, language))
    } finally {
      setSubmitting(false)
    }
  }

  return (
    <div
      className="hub-modal-backdrop"
      role="presentation"
      onMouseDown={e => {
        if (e.target === e.currentTarget && !submitting) onClose()
      }}
    >
      <div
        className="hub-modal"
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        onKeyDown={e => {
          if ((e.metaKey || e.ctrlKey) && e.key === 'Enter') {
            e.preventDefault()
            void handleSubmit()
          }
        }}
      >
        <header className="hub-modal-header">
          <div className="hub-modal-crumb" id={titleId} style={{ color: 'var(--text)', fontSize: 15 }}>
            <FolderOpen size={16} />
            <span>{isZh ? '新建项目文件夹' : 'Create Project Folder'}</span>
          </div>
          <button
            type="button"
            className="hub-btn hub-btn--ghost hub-btn--sm hub-btn--icon"
            aria-label={isZh ? '关闭' : 'Close'}
            disabled={submitting}
            onClick={onClose}
          >
            <X />
          </button>
        </header>

        <div className="hub-modal-body">
          <p className="hub-subtitle" style={{ fontSize: 13 }}>
            {isZh
              ? `在电脑上给「${projectName}」建一个文件夹，建好自动关联`
              : `Create a local folder for "${projectName}" and link it automatically`}
          </p>

          <div className="hub-field-label">
            <span>{isZh ? '放在' : 'Location'}</span>
            <div className="hub-folder-picker-row">
              <div
                className={`hub-folder-path-box${parentPick ? '' : ' hub-folder-path-box--placeholder'}`}
                title={parentPick?.displayPath ?? ''}
              >
                {parentPick
                  ? parentPick.displayPath
                  : (isZh ? '尚未选择父目录…' : 'Choose a parent folder…')}
              </div>
              <button
                type="button"
                className="hub-btn"
                disabled={picking || submitting || busy}
                onClick={() => void handlePickParent()}
              >
                {picking ? (isZh ? '选择中…' : 'Choosing…') : (isZh ? '选择…' : 'Choose…')}
              </button>
            </div>
          </div>

          <label className="hub-field-label">
            <span>{isZh ? '名称' : 'Folder Name'}</span>
            <input
              ref={folderNameRef}
              type="text"
              className="hub-input"
              value={folderName}
              disabled={submitting || busy}
              placeholder={projectName}
              onChange={e => setFolderName(e.target.value)}
            />
          </label>

          <label className="hub-field-label">
            <span>{isZh ? '里面的文件夹' : 'Subfolders'}</span>
            <select
              className="hub-select"
              value={templateId}
              disabled={submitting || busy}
              onChange={e => setTemplateId(e.target.value)}
            >
              <option value="">{isZh ? '空白文件夹' : 'Empty folder'}</option>
              {folderTemplates.map(tpl => (
                <option key={tpl.id} value={tpl.id}>
                  {tpl.name}
                </option>
              ))}
            </select>
          </label>

          {subfolders.length > 0 && (
            <div className="hub-template-preview" aria-label={isZh ? '将创建的子文件夹' : 'Subfolders preview'}>
              {subfolders.map(sub => (
                <span key={sub} className="hub-template-chip">
                  <Folder />
                  <span>{sub}</span>
                </span>
              ))}
            </div>
          )}

          {error && (
            <div className="hub-modal-error" role="alert">
              {error}
            </div>
          )}
        </div>

        <footer className="hub-modal-footer">
          <button
            type="button"
            className="hub-btn"
            disabled={submitting}
            onClick={onClose}
          >
            {isZh ? '取消' : 'Cancel'}
          </button>
          <button
            type="button"
            className="hub-btn hub-btn--primary"
            disabled={!parentPick || !folderName.trim() || submitting || busy}
            onClick={() => void handleSubmit()}
          >
            <span>
              {submitting
                ? (isZh ? '创建中…' : 'Creating…')
                : (isZh ? '新建并关联' : 'Create & Link')}
            </span>
          </button>
        </footer>
      </div>
    </div>
  )
}
