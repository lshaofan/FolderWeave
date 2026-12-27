import { useLayoutEffect, useRef, useState } from 'react'
import { ArrowLeft, Trash2 } from 'lucide-react'
import { taskProgress, type HubState, type HubTodo, type HubTodoInput } from '../bridge/hub'
import type { SearchJump } from '../bridge/hubSearch'
import { TodoAttachments } from './TodoAttachments'
import { TodoHistory } from './TodoHistory'
import { useTaskDates } from './schedule/useTaskDates'
import { ScheduleConflicts } from './schedule/ScheduleReview'
import './todoDetail.css'

type Props = {
  session: string; state: HubState; todo: HubTodo; disabled: boolean; unverified: boolean; zh: boolean; epoch: number
  save: (input: HubTodoInput, revision?: number, reject?: (code: string) => void) => Promise<boolean>
  onStale: () => void; onExpired: () => void
  back: () => void; locate: (projectId: string, todoId?: string) => void
  jump: (target: Omit<SearchJump, 'hitId' | 'revision'>) => void
}
function fields(todo: HubTodo) {
  return { title: todo.title, project: todo.projectId ?? '', task: todo.kind === 'task',
    start: todo.startDate ?? '', due: todo.dueDate ?? '', priority: todo.priority,
    contact: todo.assigneeContactId ?? '', weight: String(todo.weight ?? 1), progress: String(taskProgress(todo)) }
}
function validDate(date: string) {
  if (!date) return true
  if (!/^\d{4}-\d\d-\d\d$/.test(date) || date < '1970-01-01') return false
  const d = new Date(date + 'T00:00:00Z')
  return Number.isFinite(d.valueOf()) && d.toISOString().slice(0,10) === date
}

export function TodoDetail(props: Props) {
  const { session, epoch, state, todo, disabled, unverified, zh, save, back, locate, jump } = props
  const dates = useTaskDates(props)
  const heading = useRef<HTMLHeadingElement>(null)
  useLayoutEffect(() => { heading.current?.focus({preventScroll:true}) }, [])
  const [draft, setDraft] = useState<{ values:ReturnType<typeof fields>; revision:number }>()
  const [sub, setSub] = useState<{ title: string; revision: number }>()
  const [message, setMessage] = useState('')
  const original = fields(todo)
  const v = draft?.values ?? original
  const dirty = !!draft && JSON.stringify(original) !== JSON.stringify(v)
  const edit = (patch: Partial<typeof v>) => {
    setMessage('')
    dates.reset()
    const values = { ...v, ...patch }
    setDraft(JSON.stringify(values) === JSON.stringify(original)
      ? undefined : { values, revision: dirty ? draft!.revision : state.revision })
  }
  const stale = (dirty && draft!.revision !== state.revision) || (!!sub?.title && sub.revision !== state.revision)
  const excluded = original.task && todo.weightExcluded === true && original.weight === '0'
  const invalid = todo.milestone && !v.due
    ? (zh ? '里程碑需要截止日期。' : 'A milestone needs a due date.')
    : !validDate(v.start) || !validDate(v.due) || (v.due && v.start > v.due)
    ? (zh ? '请检查日期，开始日期不能晚于截止日期。' : 'Check the dates. Start must not follow the due date.')
    : v.task && (!/^\d+$/.test(v.weight) || +v.weight < (excluded ? 0 : 1) || +v.weight > 10000 || !/^\d+$/.test(v.progress) || +v.progress > 100)
      ? (zh ? `权重须为 ${excluded ? 0 : 1}–10000 的整数，进度须为 0–100 的整数。` : `Use whole numbers. Weight ${excluded ? 0 : 1}–10000, progress 0–100.`)
      : !v.title.trim() ? (zh ? '请填写标题。' : 'Enter a title.') : ''
  const canChange = !disabled && !stale
  const locked = !canChange || dirty || !!sub?.title
  const patch = async (input:HubTodoInput, revision = state.revision) => {
    setMessage('')
    const ok = await save({ id:todo.id,...input },revision)
    setMessage(ok ? (zh ? '已保存' : 'Saved') : (zh ? '未保存，请核对后重试。' : 'Not saved. Check and retry.'))
    return ok
  }
  const commit = async () => {
    if (!dirty || invalid || !canChange || sub?.title || dates.checking) return
    const input: HubTodoInput = {}
    if (v.title !== original.title) input.title = v.title.trim()
    if (v.project !== original.project) input.projectId = v.project || null
    if (v.start !== original.start) input.startDate = v.start || null
    if (v.due !== original.due) input.dueDate = v.due || null
    if (v.contact !== original.contact) input.assigneeContactId = v.contact || null
    if (v.priority !== original.priority) input.priority = v.priority
    if (v.task && !original.task) input.kind = 'task'
    if (v.task && (input.kind || v.weight !== original.weight)) input.weight = +v.weight
    if (v.task && v.progress !== original.progress) {
      input.progress = +v.progress
      // 旧客户端曾原样回传与完成状态矛盾的进度。明确手填该值时还须提交对应完成意图。
      if (input.kind && input.progress===todo.progress) input.completed=input.progress===100
    }
    if (dates.linked && (input.startDate !== undefined || input.dueDate !== undefined) &&
        !await dates.verify(input, draft!.revision)) return
    if (await patch(input,draft!.revision)) setDraft(undefined)
  }
  const t = (a:string,b:string) => zh ? a : b
  const project = state.projects.find(p => p.id === todo.projectId)
  const note = state.notes.find(n => n.id === todo.sourceNoteId)
  const target = todo.target
  const canLocate = project && target?.projectId === project.id && target.spaceId === state.spaceId
  return <section className="hub-page hub-todo-detail" data-search-dirty={dirty || !!sub?.title}>
    <header className="hub-topbar">
      <button type="button" className="hub-btn" onClick={back}><ArrowLeft size={15}/>{t('返回','Back')} <kbd>Esc</kbd></button>
      <h1 className="hub-title" ref={heading} tabIndex={-1}>{original.task ? t('任务详情','Task details') : t('待办详情','Todo details')}</h1>
      <button type="button" className="hub-btn" disabled={locked} onClick={() => void patch({completed:!todo.completed})}>
        {todo.completed ? t('重新打开','Reopen') : t('标为完成','Mark complete')}</button>
    </header>
    <div className="hub-todo-content">
      <form onSubmit={e => { e.preventDefault(); void commit() }}>
        <fieldset className="hub-todo-fields" disabled={disabled || !!sub?.title}>
          <label className="hub-todo-wide">{t('标题','Title')}<input className="hub-input" value={v.title} onChange={e=>edit({title:e.target.value})}/></label>
          <label>{t('所属项目','Project')}
            <select className="hub-select" value={v.project} disabled={!!target || !!todo.attachments?.length}
              onChange={e=>edit({project:e.target.value})}>
              <option value="">{t('无项目','No project')}</option>
              {state.projects.map(p=><option key={p.id} value={p.id}>{p.name}</option>)}
            </select>
          </label>
          <label>{t('负责人','Assignee')}
            <select className="hub-select" value={v.contact} onChange={e=>edit({contact:e.target.value})}>
              <option value="">{t('未指派','Unassigned')}</option>
              {v.contact && !state.contacts.some(c=>c.id===v.contact) && <option value={v.contact} disabled>{t('联系人不可用','Contact unavailable')}</option>}
              {state.contacts.map(c=><option key={c.id} value={c.id}>{[c.name,c.org,c.title].filter(Boolean).join(' · ')}</option>)}
            </select>
          </label>
          <label>{t('开始日期','Start date')}<input type="date" min="1970-01-01" max="9999-12-31" className="hub-input" value={v.start} onChange={e=>edit({start:e.target.value})}/></label>
          <label>{t('截止日期','Due date')}<input type="date" min="1970-01-01" max="9999-12-31" className="hub-input" value={v.due} onChange={e=>edit({due:e.target.value})}/></label>
          <label>{t('优先级','Priority')}
            <select className="hub-select" value={v.priority} onChange={e=>edit({priority:e.target.value as HubTodo['priority']})}>
              <option value="low">{t('低','Low')}</option><option value="medium">{t('中','Medium')}</option>
              <option value="high">{t('高','High')}</option><option value="urgent">{t('紧急','Urgent')}</option>
            </select>
          </label>
          {!v.task && <button type="button" className="hub-btn" onClick={()=>edit({task:true})}>{t('升级为任务','Upgrade to task')}</button>}
          {v.task && <span>{+v.progress===100 ? t('已完成','Completed') : t('进行中','In progress')}</span>}
          {v.task && <>
            <label>{t('权重','Weight')}<input type="number" min={excluded ? 0 : 1} max={10000} className="hub-input" value={v.weight} onChange={e=>edit({weight:e.target.value})}/></label>
            <label>{t('进度 (%)','Progress (%)')}<input type="number" min={0} max={100} className="hub-input" value={v.progress} onChange={e=>edit({progress:e.target.value})}/></label>
          </>}
        </fieldset>
        {v.task && (
          <div className="hub-todo-line">
            {todo.milestone && <span>{t('里程碑','Milestone')}</span>}
            {excluded && v.weight === '0' && <span>{t('权重为 0，不计入加权进度。','Zero weight excludes this task from weighted progress.')}</span>}
            {todo.dependencies?.map(id => <span key={id}>{t('前置任务','Predecessor')} · {dates.title(id)}</span>)}
            {!!todo.projectId && <small>{t('在项目甘特图中调整依赖、里程碑和零权重。','Use the project Gantt chart to edit dependencies, milestones and zero weight.')}</small>}
          </div>
        )}
        {invalid && <div role="alert">{invalid}</div>}
        {dates.error && <div role="alert">{dates.error}</div>}
        <ScheduleConflicts conflicts={dates.conflicts} task={dates.title} zh={zh} />
        <div className="hub-todo-line">
          <button type="submit" className="hub-btn hub-btn--primary" disabled={!dirty || !!invalid || !canChange || !!sub?.title || dates.checking}>{dates.checking ? t('核对排期…','Checking schedule…') : t('保存更改','Save changes')}</button>
          {dirty && <button type="button" className="hub-btn" onClick={()=>{dates.reset();setDraft(undefined);setMessage('')}}>{t('放弃更改','Discard changes')}</button>}
          {message && <span role="status">{message}</span>}
        </div>
      </form>
      {stale && <div role="alert">{t('工作台已变化，请保留输入后放弃更改并重新核实。','Workspace changed. Copy your input, then discard and review.')}</div>}
      <section>
        <h2>{t('子待办','Subtasks')} · {todo.subtasks.filter(s=>s.done).length}/{todo.subtasks.length}</h2>
        {todo.subtasks.map(s=><div className="hub-todo-line" key={s.id}>
          <label><input type="checkbox" disabled={locked} checked={s.done} onChange={() => void patch({
            subtasks:todo.subtasks.map(x=>x.id===s.id ? {...x,done:!s.done} : x),
          })}/> {s.title}</label>
          <button type="button" className="hub-icon-btn" disabled={locked} aria-label={t('移除子待办 ','Remove subtask ')+s.title}
            onClick={()=>void patch({subtasks:todo.subtasks.filter(x=>x.id!==s.id)})}><Trash2 size={14}/></button>
        </div>)}
        <form className="hub-todo-line" onSubmit={async e=>{
          e.preventDefault()
          if (!sub?.title.trim() || !canChange || dirty) return
          if (await patch({subtasks:[...todo.subtasks,{id:crypto.randomUUID(),title:sub.title.trim(),done:false}]},sub.revision)) setSub(undefined)
        }}>
          <input className="hub-input" disabled={disabled || dirty} aria-label={t('子待办标题','Subtask title')}
            placeholder={t('添加子待办','Add subtask')} value={sub?.title ?? ''}
            onChange={e=>setSub({title:e.target.value,revision:sub?.title ? sub.revision : state.revision})}/>
          <button className="hub-btn" disabled={!canChange || dirty || !sub?.title.trim()}>{t('添加子待办','Add subtask')}</button>
          {sub?.title && <button className="hub-btn" type="button" onClick={()=>setSub(undefined)}>{t('取消','Cancel')}</button>}
        </form>
      </section>
      {(todo.projectId || todo.sourceNoteId || target) && <section>
        <h2>{t('来源','Source')}</h2>
        <div className="hub-todo-line">
          {todo.projectId && <button className="hub-btn" disabled={unverified || !project} onClick={()=>project && locate(project.id)}>{project?.name ?? t('项目不可用','Project unavailable')}</button>}
          {target && <button className="hub-btn" disabled={unverified || !canLocate} onClick={()=>locate(target.projectId,todo.id)}>
            {target.kind==='file' ? t('定位文件','Find file') : t('定位目录','Find folder')}</button>}
          {todo.sourceNoteId && <button className="hub-btn" disabled={unverified || !note} onClick={()=>note && jump({kind:'note',id:note.id,projectId:null,folderId:null,relPath:null,catalogRevision:null})}>
            {note ? t('查看来源便签','View source note') : t('来源便签不可用','Source note unavailable')}</button>}
        </div>
      </section>}
      {!unverified && <TodoAttachments key={'files'+epoch+'-'+state.revision} session={session} state={state} todo={todo}
        locked={locked} zh={zh} save={patch} locate={file=>jump({kind:'file',id:file.stableId,projectId:file.projectId,
          folderId:file.folderId,relPath:file.relPath,catalogRevision:file.catalogRevision})}/>}
      {!unverified && <TodoHistory key={'history'+epoch+'-'+state.revision} session={session} spaceId={state.spaceId}
        revision={state.revision} todo={todo} zh={zh}/>}
    </div>
  </section>
}
