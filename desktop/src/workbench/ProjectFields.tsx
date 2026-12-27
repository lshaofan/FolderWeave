import { useRef, useState } from 'react'
import { Eraser, Pin, PinOff } from 'lucide-react'
import type { HubProject, HubProjectUpdateInput, HubState, ProgressMode, ProjectStatus } from '../bridge/hub'
import './projectFields.css'

export type UpdateProject = (id: string, patch: HubProjectUpdateInput, revision?: number) => Promise<boolean>
type FieldProps = {
  project: HubProject
  state: HubState
  readOnly: boolean
  zh: boolean
  update: UpdateProject
}

const modes = {
  manual: ['手动', 'Manual'], byTaskCount: ['按任务数', 'Task count'], byWeight: ['按权重', 'Task weight'],
  byStage: ['按阶段', 'Stage'], bySubprojects: ['按子项目', 'Subprojects'],
}
const statuses = {
  notStarted: ['未开始', 'Not started'], inProgress: ['进行中', 'In progress'], paused: ['已暂停', 'Paused'],
  completed: ['已完成', 'Completed'], cancelled: ['已取消', 'Cancelled'], archived: ['已归档', 'Archived'],
}

function projectMode(p: HubProject): ProgressMode {
  return p.progressMode ?? (p.manualProgress ? 'manual' : 'byStage')
}

export function progressBasis(p: HubProject, zh: boolean) {
  const basis = p.progressBasis
  const mode = projectMode(p)
  if (!basis) return modes[mode][zh ? 0 : 1]
  if (zh) return basis
  if (mode === 'byTaskCount') return 'Tasks completed · ' + (basis.match(/\d+\/\d+/)?.[0] ?? '0/0')
  if (mode === 'byWeight') {
    if (basis.includes('总权重为 0')) return 'Weighted · total weight is zero'
    const counts = basis.match(/总权重 (\d+)，共 (\d+) 项/)
    return counts ? `Weighted · ${counts[2]} tasks · total weight ${counts[1]}` : 'Weighted · no tasks'
  }
  if (mode === 'byStage') return basis.startsWith('按阶段计算：') ? 'Stage · ' + basis.slice(6) : 'Stage removed · last progress retained'
  if (mode === 'bySubprojects') {
    const count = basis.match(/汇总 (\d+) 个子项目/)?.[1]
    return count ? count + (count === '1' ? ' subproject' : ' subprojects') + ' · Weighted ' + p.progress + '%' : 'No subprojects'
  }
  return 'Manual'
}

export function ownerOptions(state: HubState) {
  const contacts = state.contacts ?? []
  const labels = contacts.map(c => [c.name, c.org, c.title].filter(Boolean).join(' · '))
  const seen = new Set<string>(), repeated = new Set<string>()
  for (const label of labels) {
    if (seen.has(label)) repeated.add(label)
    seen.add(label)
  }
  return new Map(contacts.map((c,i) => {
    const label = labels[i]!
    return [c.id, repeated.has(label) ? label + ' · #' + c.id : label]
  }))
}

export function projectOwners(project: HubProject, options: Map<string, string>, zh: boolean) {
  const id = project.ownerContactId
  if (id) return [[id, options.get(id) ?? (zh ? '联系人不可用' : 'Contact unavailable')]] as const
  if (id === null) return []
  return project.members.filter(m => m.role === 'owner').map(m => ['legacy:' + m.name, m.name] as const)
}

export function ProjectSummary({project, owners, zh}: Pick<FieldProps, 'project' | 'zh'> & {owners: Map<string,string>}) {
  const label = [
    project.lifecycleStatus && statuses[project.lifecycleStatus]?.[zh ? 0 : 1],
    projectOwners(project, owners, zh).map(([,name]) => name).join(' / '),
    progressBasis(project, zh),
  ].filter(Boolean).join(' · ')
  return <span className="hub-project-summary" title={label}>{label}</span>
}

export function ProjectOwner({project, owners, zh, update, readOnly}: FieldProps & {owners: Map<string,string>}) {
  const id = project.ownerContactId
  const placeholder = projectOwners(project, owners, zh).map(([,name]) => name).join(' / ')
  const legacy = id === undefined && !!placeholder
  // 旧成员只负责展示，不能作为联系人 ID 提交，也不能占用清空选项。
  let legacyKey = 'legacy-owner'
  while (legacy && owners.has(legacyKey)) legacyKey += ':'
  return <select className="hub-select hub-select--sm hub-project-owner" value={legacy ? legacyKey : id ?? ''} disabled={readOnly}
    aria-label={zh ? '负责人' : 'Owner'} title={placeholder}
    onChange={e => {
      const option = e.currentTarget.selectedOptions[0]
      if (!option || option.disabled || (option.value && !owners.has(option.value))) return
      void update(project.id, {ownerContactId: option.value || null})
    }}>
    {legacy && <option value={legacyKey} disabled>{placeholder}</option>}
    <option value="">{zh ? '未指定负责人' : 'No owner'}</option>
    {id && !owners.has(id) && <option value={id} disabled>{placeholder}</option>}
    {Array.from(owners, ([key, label]) => <option key={key} value={key}>{label}</option>)}
  </select>
}

export function ProjectStage({project, state, zh, readOnly, update}: FieldProps) {
  return <select className="hub-select hub-select--sm" aria-label={zh ? '项目阶段' : 'Project stage'}
    value={project.stageId} disabled={readOnly} onChange={e => void update(project.id, {stageId: e.target.value})}>
    {!state.prefs.stages.some(s => s.id === project.stageId) &&
      <option disabled value={project.stageId}>{zh ? '未归类阶段' : 'Unclassified'}</option>}
    {state.prefs.stages.map(stage => <option key={stage.id} value={stage.id}>{stage.name}</option>)}
  </select>
}

export function ProjectStatusField({project, zh, readOnly, update}: FieldProps) {
  return <select className="hub-select hub-select--sm" aria-label={zh ? '项目状态' : 'Project status'}
    value={project.lifecycleStatus ?? ''} disabled={readOnly}
    onChange={e => void update(project.id, {lifecycleStatus:e.target.value as ProjectStatus})}>
    {!project.lifecycleStatus && <option value="" disabled>{zh ? '未设置状态' : 'No status'}</option>}
    {Object.entries(statuses).map(([key,label]) => <option key={key} value={key}>
      {label[zh ? 0 : 1]}
      {project.lifecycleStatus === 'archived' && project.previousLifecycleStatus === key &&
        (zh ? '（归档前）' : ' (before archive)')}
    </option>)}
  </select>
}

export function ProjectDate({field, label, project, zh, readOnly, update, state}: FieldProps & {field:'startDate'|'dueDate'; label?:string}) {
  const [invalid, setInvalid] = useState(false)
  const start = field === 'startDate'
  const error = zh ? '开始日期不能晚于截止日期' : 'Start date cannot follow due date'
  const revision = useRef<number | null>(null)
  return <>
    <input type="date" className="hub-input hub-input--sm hub-num hub-project-date" min="1970-01-01" max="9999-12-31"
      aria-label={label ?? (start ? (zh ? '开始日期' : 'Start date') : (zh ? '截止日期' : 'Due date'))}
      value={project[field] ?? ''} disabled={readOnly} aria-invalid={invalid}
      onFocus={() => { revision.current = state.revision }} onBlur={() => { revision.current = null }}
      onChange={e => {
        const value = e.target.value || null
        const from = start ? value : project.startDate, to = start ? project.dueDate : value
        if (from && to && from > to) { setInvalid(true); return }
        setInvalid(false)
        if (e.target.validity.valid && value !== project[field]) {
          const before = revision.current ?? state.revision
          revision.current = null
          void update(project.id, {[field]:value}, before)
        }
      }} />
    {invalid && <span className="hub-project-date-error" role="alert">{error}</span>}
  </>
}

export function ProjectProgress({project, state, zh, readOnly, update}: FieldProps) {
  const [value,setValue] = useState<number>()
  const drag = useRef<{revision:number; progress:number} | null>(null)
  const progress = value ?? project.progress
  const mode = projectMode(project)
  const basis = progressBasis(project, zh)
  const cancel = () => { drag.current = null; setValue(undefined) }
  const commit = () => {
    const draft = drag.current
    cancel()
    if (!draft || (draft.progress === project.progress && mode === 'manual')) return
    void update(project.id, {progress:draft.progress, progressMode:'manual'}, draft.revision)
  }
  return <div className="hub-project-progress">
    <div className="hub-progress-cell">
      <input type="range" min="0" max="100" step="1" value={progress} disabled={readOnly}
        aria-label={zh ? '项目进度' : 'Project progress'} aria-valuetext={progress+'%'}
        style={{'--slider-progress':progress+'%', '--slider-fill-color':project.color ?? 'var(--accent)'} as React.CSSProperties}
        onChange={e => {
          const next = Number(e.target.value)
          drag.current = {revision:drag.current?.revision ?? state.revision, progress:next}
          setValue(next)
        }}
        onPointerUp={commit} onMouseUp={commit} onKeyUp={commit} onBlur={commit} onPointerCancel={cancel}
        onKeyDown={e => { if (e.key === 'Escape') cancel() }} />
      <span className="hub-progress-pct">{progress}%</span>
    </div>
    <select className="hub-select hub-select--sm" aria-label={zh ? '进度方式' : 'Progress mode'}
      value={mode} disabled={readOnly}
      onChange={e => void update(project.id, {progressMode:e.target.value as ProgressMode})}>
      {Object.entries(modes).map(([key,label]) => <option key={key} value={key}>{label[zh ? 0 : 1]}</option>)}
    </select>
    {basis !== modes[mode][zh ? 0 : 1] && <span className="hub-project-summary">{basis}</span>}
  </div>
}

export function ProjectActions({project, state, readOnly, zh, update}: FieldProps) {
  const pin = project.pinned ? (zh ? '取消置顶' : 'Unpin') : (zh ? '置顶项目' : 'Pin project')
  const clear = zh ? '清除颜色' : 'Clear color'
  const color = project.color ?? state.prefs.stages.find(s => s.id === project.stageId)?.color ?? '#64748b'
  const revision = useRef<number | null>(null)
  return <div className="hub-project-actions">
    <button type="button" className="hub-btn hub-btn--sm hub-btn--ghost" disabled={readOnly}
      title={pin} aria-label={pin} aria-pressed={project.pinned} onClick={() => void update(project.id,{pinned:!project.pinned})}>
      {project.pinned ? <PinOff size={14} /> : <Pin size={14} />}
    </button>
    <input type="color" disabled={readOnly} aria-label={zh ? '项目颜色' : 'Project color'} title={zh ? '项目颜色' : 'Project color'}
      value={color} onClick={() => { revision.current = state.revision }}
      onChange={e => {
        const base = revision.current ?? state.revision
        revision.current = null
        void update(project.id,{color:e.target.value.toUpperCase()},base)
      }} />
    <button type="button" className="hub-btn hub-btn--sm hub-btn--ghost" disabled={readOnly || !project.color}
      title={clear} aria-label={clear} onClick={() => void update(project.id,{color:null})}><Eraser size={14}/></button>
  </div>
}

// 文本先进入本地草稿，失焦提交时只能使用开始编辑时的修订。
export function useProjectText(project: HubProject, revision: number, update: UpdateProject) {
  type Key = 'name' | 'location' | 'department' | 'code' | 'notes'
  type Draft = {value: string; revision: number}
  const [drafts, setDrafts] = useState<Partial<Record<Key, Draft>>>({})
  const commit = async (field: Key) => {
    const draft = drafts[field]
    if (!draft) return
    const value = field === 'notes' ? draft.value : draft.value.trim()
    if (!(field === 'name' && !value) && value !== project[field] &&
      !await update(project.id, {[field]:value}, draft.revision)) return
    setDrafts(current => current[field] === draft ? {...current,[field]:undefined} : current)
  }
  const field = (key: Key) => ({
    value: drafts[key]?.value ?? project[key] ?? '',
    onChange: (e: React.ChangeEvent<HTMLInputElement | HTMLTextAreaElement>) => {
      const value = e.target.value
      setDrafts(current => ({...current, [key]: value === project[key] ? undefined :
        {value, revision: current[key]?.revision ?? revision}}))
    },
    onBlur: () => void commit(key),
  })
  return {field, dirty:Object.values(drafts).some(Boolean)}
}
