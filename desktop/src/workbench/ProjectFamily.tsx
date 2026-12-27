import { PublicMaterials, ShareVersion } from './FamilySharing'
import { useLayoutEffect, useState } from 'react'
import { ArrowLeft, ChevronRight, Network } from 'lucide-react'
import type { HubState, HubProject, HubWriteGuard } from '../bridge/hub'
import { changeRelation, type ProjectRelation } from '../bridge/hubFamily'
import { ProjectProgress, progressBasis, type UpdateProject } from './ProjectFields'
import { ancestors } from './projectTree'
import './projectFamily.css'

export type FamilyProps = {
  project: HubProject
  state: HubState
  session: string
  zh: boolean
  readOnly: boolean
  busy: boolean
  blocked: boolean
  epoch: number
  onBack: () => void
  open: (projectId: string) => void
  select: (projectId: string) => void
  onExpired: () => void
  onStale: () => void
  update: UpdateProject
  save: (
    revision: number,
    send: (guard: HubWriteGuard) => Promise<HubState>,
    reject?: (code: string) => void,
  ) => Promise<boolean>
}
type Form = { kind: 'create' | 'attach'; revision: number }
export type Change = (
  input: ProjectRelation,
  revision: number,
  rejected?: (code: string) => void,
) => Promise<boolean>

export function ProjectFamily(props: FamilyProps) {
  const { project, state, session, zh, busy, readOnly, blocked, select, open, save } = props
  const [form, setForm] = useState<Form>()
  const [sharing, share] = useState<string>()
  const [tick, setTick] = useState(0)
  const refresh = () => setTick((n) => n + 1)
  const parent = state.projects.find((p) => p.id === project.parentId)
  const child = state.projects.find((p) => p.id === sharing && p.parentId === project.id)
  const key = JSON.stringify([session, state.spaceId, state.revision, props.epoch, tick])
  useLayoutEffect(() => {
    const changed = (event: Event) => {
      const detail = (event as CustomEvent).detail
      if (event.type === 'folderweave-change' && detail?.kind !== 'project') return
      if (
        event.type === 'folderweave-hub-file-changed' &&
        (detail?.spaceId !== state.spaceId || ![project.id, project.parentId].includes(detail.projectId))
      )
        return
      refresh()
    }
    const events = ['folderweave-change', 'folderweave-hub-file-changed', 'focus']
    events.forEach((event) => window.addEventListener(event, changed))
    return () => events.forEach((event) => window.removeEventListener(event, changed))
  }, [state.spaceId, project.id, project.parentId])
  const [notice, setNotice] = useState('')
  const trail = ancestors(project, state.projects)
  const children = state.projects.filter((p) => p.parentId === project.id)
  const writable = !readOnly && !busy && !blocked
  const close = () => {
    setForm(undefined)
    share(undefined)
  }
  const change: Change = async (input, revision, rejected) => {
    if (!writable) return false
    setNotice('')
    if (revision !== state.revision) {
      props.onStale()
      return false
    }
    const ok = await save(revision, (guard) => changeRelation(session, input, guard), rejected)
    if (ok) {
      close()
      setNotice(
        {
          create: zh ? '已创建子项目' : 'Subproject created',
          attach: zh ? '已关联项目' : 'Project linked',
          detach: zh ? '已拆出为独立项目' : 'Project detached',
          share: zh ? '已共享版本' : 'Version shared',
          unshare: zh ? '已移除引用' : 'Reference removed',
        }[input.op],
      )
    }
    return ok
  }
  const begin = (kind: Form['kind']) => {
    setNotice('')
    setForm({ kind, revision: state.revision })
  }
  const detach = (child: HubProject) => {
    if (
      !child.parentId ||
      !writable ||
      !confirm(
        zh
          ? '拆出「' + child.name + '」为独立项目？将移除它对上级公共资料的引用，不移动目录和原件。'
          : 'Detach “' +
              child.name +
              '”? References to its parent’s shared files will be removed. Folders and originals stay in place.',
      )
    )
      return
    void change({ op: 'detach', parentId: child.parentId, projectId: child.id }, state.revision)
  }
  return (
    <section className="hub-page hub-family">
      <header className="hub-topbar">
        <div className="hub-topbar-title-row">
          <button className="hub-btn hub-btn--ghost" disabled={busy} onClick={form || child ? close : props.onBack}>
            <ArrowLeft size={16} />
            {zh ? '返回' : 'Back'}
          </button>
          <h1 className="hub-title">{zh ? '项目层级' : 'Project hierarchy'}</h1>
        </div>
      </header>
      <div className="family-page" key={form?.kind ?? child?.id ?? 'main'}>
        <nav className="family-line" aria-label={zh ? '上级项目' : 'Parent projects'}>
          {trail.map((p) =>
            p.id === project.id ? (
              <strong key={p.id}>{p.name}</strong>
            ) : (
              <span className="family-line" key={p.id}>
                <button
                  className="hub-btn hub-btn--ghost"
                  disabled={busy || !!form || !!child}
                  onClick={() => select(p.id)}
                >
                  {p.name}
                </button>
                <ChevronRight size={14} />
              </span>
            ),
          )}
        </nav>
        {notice && (
          <div role="status" className="family-notice">
            {notice}
          </div>
        )}
        {form ? (
          <LinkForm {...props} form={form} trail={trail} change={change} cancel={close} />
        ) : child ? (
          blocked ? (
            <p role="alert">{zh ? '请刷新工作台后重新核实版本。' : 'Refresh the workspace to verify versions.'}</p>
          ) : (
            <ShareVersion key={key} {...props} change={change} child={child} refresh={refresh} cancel={close} />
          )
        ) : (
          <>
            <div className="family-line">
              <span className="family-grow hub-subtitle">
                {[project.department, project.location].filter(Boolean).join(' · ')}
              </span>
              {!readOnly && project.parentId && (
                <button className="hub-btn" disabled={!writable} onClick={() => detach(project)}>
                  {zh ? '拆出为独立项目' : 'Detach from parent'}
                </button>
              )}
              <button className="hub-btn" disabled={busy} onClick={() => open(project.id)}>
                {zh ? '打开项目' : 'Open project'}
              </button>
            </div>
            <ProjectProgress project={project} state={state} update={props.update} zh={zh} readOnly={!writable} />
            {parent && !blocked && (
              <PublicMaterials key={key} {...props} change={change} refresh={refresh} parent={parent} />
            )}
            <section>
              <div className="family-line">
                <h2 className="family-grow">
                  <Network size={16} />
                  {zh ? '直属子项目' : 'Direct subprojects'} · {children.length}
                </h2>
                {!readOnly && (
                  <>
                    <button className="hub-btn" disabled={!writable} onClick={() => begin('attach')}>
                      {zh ? '关联已有项目' : 'Link existing project'}
                    </button>
                    <button
                      className="hub-btn hub-btn--primary"
                      disabled={!writable}
                      onClick={() => begin('create')}
                    >
                      {zh ? '新建子项目' : 'New subproject'}
                    </button>
                  </>
                )}
              </div>
              {!children.length && <p className="hub-subtitle">{zh ? '暂无子项目' : 'No subprojects'}</p>}
              {children.map((child) => (
                <div className="family-line family-item" key={child.id}>
                  <div className="family-grow">
                    <strong>{child.name}</strong>
                    <div className="hub-subtitle">
                      {[child.code, child.location, child.progress + '%', progressBasis(child, zh)]
                        .filter(Boolean)
                        .join(' · ')}
                    </div>
                  </div>
                  <button
                    className="hub-btn"
                    aria-label={(zh ? '查看层级' : 'View hierarchy') + ' · ' + child.name}
                    disabled={busy}
                    onClick={() => select(child.id)}
                  >
                    {zh ? '查看层级' : 'Hierarchy'}
                  </button>
                  <button className="hub-btn" disabled={busy} onClick={() => open(child.id)}>
                    {zh ? '打开' : 'Open'}
                  </button>
                  {!readOnly && (
                    <button
                      className="hub-btn"
                      disabled={!writable}
                      onClick={() => {
                        setNotice('')
                        share(child.id)
                      }}
                    >
                      {zh ? '共享版本' : 'Share version'}
                    </button>
                  )}
                  {!readOnly && (
                    <button className="hub-btn" disabled={!writable} onClick={() => detach(child)}>
                      {zh ? '拆出' : 'Detach'}
                    </button>
                  )}
                </div>
              ))}
            </section>
          </>
        )}
      </div>
    </section>
  )
}

function LinkForm({
  project,
  state,
  zh,
  blocked,
  busy,
  form,
  trail,
  cancel,
  change,
}: FamilyProps & { form: Form; trail: HubProject[]; cancel: () => void; change: Change }) {
  const [name, setName] = useState('')
  const [id, setId] = useState('')
  const [inherit, setInherit] = useState({ department: false, location: false, members: false })
  const ignore = new Set(trail.map((p) => p.id))
  const choices = state.projects.filter((p) => !p.parentId && !ignore.has(p.id))
  const create = form.kind === 'create'
  const valid = create ? !!name.trim() : choices.some((p) => p.id === id)
  const stale = state.revision !== form.revision
  const submit = () => {
    if (!valid || blocked || busy || stale) return
    const args = { parentId: project.id, inherit }
    void change(
      create ? { ...args, op: 'create', name: name.trim() } : { ...args, op: 'attach', projectId: id },
      form.revision,
    )
  }
  return (
    <form
      className="family-form"
      data-search-dirty={!!(name || id || Object.values(inherit).some(Boolean))}
      onSubmit={(e) => {
        e.preventDefault()
        submit()
      }}
    >
      <h2>{create ? (zh ? '新建子项目' : 'New subproject') : zh ? '关联已有项目' : 'Link existing project'}</h2>
      {create ? (
        <label>
          {zh ? '子项目名称' : 'Subproject name'}
          <input
            className="hub-input"
            autoFocus
            disabled={busy}
            value={name}
            onChange={(e) => setName(e.target.value)}
          />
        </label>
      ) : (
        <label>
          {zh ? '选择已有项目' : 'Choose an existing project'}
          <select className="hub-select" disabled={busy} value={id} onChange={(e) => setId(e.target.value)}>
            <option value="">
              {choices.length
                ? zh
                  ? '请选择独立项目'
                  : 'Choose a standalone project'
                : zh
                  ? '没有可关联的独立项目'
                  : 'No standalone projects available'}
            </option>
            {choices.map((p, i) => (
              <option key={p.id} value={p.id}>
                {[p.name, p.code, p.department, p.location, '#' + (i + 1)].filter(Boolean).join(' · ')}
              </option>
            ))}
          </select>
        </label>
      )}
      <fieldset disabled={busy}>
        <legend>{zh ? '从上级一次性继承' : 'Copy once from parent'}</legend>
        {(['department', 'location', 'members'] as const).map((key, i) => (
          <label key={key}>
            <input
              type="checkbox"
              aria-label={(zh ? ['单位', '地点', '人员'] : ['Organization', 'Location', 'People'])[i]}
              checked={inherit[key]}
              onChange={(e) => setInherit({ ...inherit, [key]: e.target.checked })}
            />
            <span>{(zh ? ['单位', '地点', '人员'] : ['Organization', 'Location', 'People'])[i]}</span>
            <small aria-hidden="true">
              {key === 'members'
                ? zh
                  ? '负责人、成员和项目角色'
                  : 'Owner, members and project roles'
                : project[key] || (zh ? '未填写' : 'Not set')}
            </small>
          </label>
        ))}
      </fieldset>
      <p className="hub-subtitle">
        {zh ? '目录、画布和任务各自独立。' : 'Folders, canvases and tasks stay independent.'}
        {!create &&
          (zh
            ? '勾选的单位、地点和负责人将替换原值，成员与项目角色合并。'
            : 'Selected organization, location and owner replace existing values. Members and project roles are merged.')}
      </p>
      {stale && (
        <p role="alert">
          {zh ? '工作台已变化，请返回后重新选择。' : 'Workspace changed. Go back and select again.'}
        </p>
      )}
      <div className="family-line">
        <button className="hub-btn" type="button" disabled={busy} onClick={cancel}>
          {zh ? '取消' : 'Cancel'}
        </button>
        <button className="hub-btn hub-btn--primary" disabled={!valid || busy || blocked || stale}>
          {create ? (zh ? '创建并关联' : 'Create and link') : zh ? '确认关联' : 'Confirm link'}
        </button>
      </div>
    </form>
  )
}
