import { TodoEntry, todoRow } from './TodoEntry'
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import { ListTodo } from 'lucide-react'
import { errorCode } from '../bridge/errors'
import {
  hubTargetResolve, hubTodoTargets,
  type HubFolderEntriesReply, type HubProject, type HubResolvedTarget, type HubState,
  type HubTodo, type HubTodoInput, type HubTodoPriority, type HubTodoTargets,
} from '../bridge/hub'

import { useRootBatches } from './useRootBatches'

type TargetRow = HubTodoTargets['entries'][number]
export type TodoChoice = { draftId?: string; detached?: boolean; folderId: string; kind: 'file' | 'folder'; relPath: string[]; revision: number }
export type SaveLinkedTodo = (input: HubTodoInput, revision: number, onRejected?: (code: string) => void) => Promise<boolean>

// 每个有绑定的根只发一次批查。换修订、手动刷新、撤权或切项目后旧请求不再能发布结果。
export function useTodoTargets(
  session: string, project: HubProject, state: HubState, listings: Record<string, HubFolderEntriesReply>,
  loading: Record<string, boolean>, invalidate: (folderId: string, code: string) => void,
) {
  const wanted = useMemo(() => new Set(state.todos.flatMap(({ projectId, target }) =>
    target?.spaceId === state.spaceId && target.projectId === project.id && projectId === project.id ? [target.folderId] : [])),
    [state.todos, state.spaceId, project.id])
  const { batches, discardBatch } = useRootBatches(session, project, state, listings, loading, invalidate, wanted, hubTodoTargets)
  const rows = useMemo(() => {
    const rows = new Map<string, TargetRow>()
    for (const [id, batch] of batches) {
      for (const row of batch.entries) {
        if (row.openCount) rows.set(id + '::' + row.relPath.join('/'), row)
      }
    }
    return rows
  }, [batches])
  return { rows, batches, discardBatch }
}

export function TodoBadge({ row, zh, onClick }: { row?: TargetRow; zh: boolean; onClick: () => void }) {
  if (!row?.openCount) return null
  const label = zh ? '查看 ' + row.openCount + ' 条未完成待办' : 'View open todos (' + row.openCount + ')'
  return (
    <button type="button" className="hub-pill hub-linked-count" aria-label={label} title={label}
      onPointerDown={e => e.stopPropagation()} onClick={onClick}>
      <ListTodo size={12} />{row.openCount}
    </button>
  )
}

export function NodeTodos({ todos, zh, disabled, complete, close }: {
  todos: HubTodo[]; zh: boolean; disabled: boolean; complete: (id: string) => void; close: () => void
}) {
  return (
    <div className="hub-linked-bar">
      {todos.map(todo => (
        <div className="hub-linked-todo-row" key={todo.id} {...todoRow(todo.id)}>
        <button type="button" className="hub-btn hub-btn--sm" disabled={disabled}
          aria-label={(zh ? '完成关联待办 ' : 'Complete linked todo ') + todo.title} onClick={() => complete(todo.id)}>
          <span className="hub-check" /><span className="hub-linked-name">{todo.title}</span>
        </button>
        <TodoEntry todo={todo} zh={zh} />
        </div>
      ))}
      <button type="button" className="hub-btn hub-btn--sm" onClick={close}>{zh ? '关闭' : 'Close'}</button>
    </div>
  )
}

export function LinkedTodoForm({ session, spaceId, project, choice, reconnect, zh, disabled, onFailure, save, close }: {
  session: string; spaceId: string; project: HubProject; choice: TodoChoice; reconnect?: HubTodo; zh: boolean
  disabled: boolean; onFailure: (code: string) => void; save: SaveLinkedTodo; close: (saved: boolean) => void
}) {
  const [title, setTitle] = useState('')
  const [dueDate, setDueDate] = useState('')
  const [priority, setPriority] = useState<HubTodoPriority>('medium')
  const [resolved, setResolved] = useState<HubResolvedTarget>()
  const [failed, setFailed] = useState(false)
  const [saving, setSaving] = useState(false)
  const onError = useRef(onFailure)
  useLayoutEffect(() => { onError.current = onFailure })
  const { folderId, kind, relPath, revision } = choice
  const projectId = project.id
  const root = project.folders.find(f => f.id === folderId)
  const detached = choice.detached || root?.status !== 'available'
  useEffect(() => {
    if (detached) {
      setResolved(undefined)
      return
    }
    let active = true
    void hubTargetResolve(session, {
      spaceId, projectId, folderId, kind, expectedRevision: revision, selector: { by: 'entry', relPath },
    }).then(reply => {
      if (active) setResolved(reply)
    }).catch(err => {
      if (!active) return
      setFailed(true)
      onError.current(String(errorCode(err)))
    })
    return () => { active = false }
  }, [session, spaceId, projectId, folderId, kind, revision, relPath, detached])

  const submit = async () => {
    if (detached || !resolved || disabled || saving || failed || (!reconnect && !title.trim())) return
    const target = { spaceId, projectId, folderId, kind, stableId: resolved.stableId, catalogRevision: resolved.catalogRevision }
    setSaving(true)
    try {
      const saved = await save(reconnect
        ? { id: reconnect.id, projectId, reconnectFrom: reconnect.target, target }
        : { title: title.trim(), dueDate: dueDate || null, priority, projectId, target }, revision, code => {
          setFailed(true)
          onError.current(code)
        })
      if (saved) close(true)
    } finally {
      setSaving(false)
    }
  }

  if (detached && reconnect) return null
  const label = detached ? '' : [root?.name, ...relPath].join(' / ')
  return (
    <form data-search-dirty={!!(title || dueDate || priority !== 'medium')} className="hub-linked-bar" aria-label={zh ? '关联待办' : 'Linked todo'}
      onSubmit={e => { e.preventDefault(); void submit() }}>
      {detached ? <span role="status">{zh ? '目标不可用，可复制下方草稿' : 'Target unavailable. You can copy the draft.'}</span> :
        failed ? <span role="alert">{zh ? '目标已变化，请重新选择。' : 'Target changed. Select again.'}</span> :
        <span className="hub-linked-name" title={label}>{label}</span>}
      {reconnect ? <strong className="hub-linked-name">{reconnect.title}</strong> : <>
        <input autoFocus className="hub-input" aria-label={zh ? '关联待办标题' : 'Linked todo title'}
          placeholder={zh ? '待办标题' : 'Todo title'} value={title} disabled={saving} readOnly={detached}
          onChange={e => setTitle(e.target.value)} />
        <input type="date" className="hub-input" aria-label={zh ? '待办期限' : 'Due date'}
          value={dueDate} disabled={saving} readOnly={detached} onChange={e => setDueDate(e.target.value)} />
        <select className="hub-select" aria-label={zh ? '待办优先级' : 'Priority'} disabled={saving || detached}
          value={priority} onChange={e => setPriority(e.target.value as HubTodoPriority)}>
          <option value="low">{zh ? '低' : 'Low'}</option>
          <option value="medium">{zh ? '中' : 'Medium'}</option>
          <option value="high">{zh ? '高' : 'High'}</option>
          <option value="urgent">{zh ? '紧急' : 'Urgent'}</option>
        </select>
      </>}
      <button className="hub-btn hub-btn--primary hub-btn--sm" type="submit"
        disabled={detached || disabled || saving || failed || !resolved || (!reconnect && !title.trim())}>
        {reconnect ? (zh ? '确认重连' : 'Confirm reconnection') : (zh ? '保存关联待办' : 'Save linked todo')}
      </button>
      <button type="button" className="hub-btn hub-btn--sm" disabled={saving} onClick={() => close(false)}>
        {zh ? '取消' : 'Cancel'}
      </button>
    </form>
  )
}

// 批查限定根及当前修订。祖先读取完成后再按稳定记录复核，目录变化时不按旧位置选中替代文件。
export function useTodoJump(
  session: string,
  todo: HubTodo | undefined,
  batch: HubTodoTargets | undefined,
  available: boolean,
  handlers: {
    load: (folderId: string, path: string[], name: string) => Promise<HubFolderEntriesReply | undefined>
    onFound: (target: HubResolvedTarget, entry?: HubFolderEntriesReply['entries'][number]) => void
    onFailure: (folderId: string, code: string) => void
  },
) {
  const current = useRef(handlers)
  useLayoutEffect(() => { current.current = handlers })
  const [error, setError] = useState<string>()
  useLayoutEffect(() => {
    setError(undefined)
    if (!todo?.target || !available || !batch) return
    const { spaceId, projectId, folderId, kind, stableId } = todo.target
    const match = (row: { stableId: string; aliasIds?: string[]; kind: string; todoIds: string[] }) =>
      (row.stableId === stableId || row.aliasIds?.includes(stableId)) && row.kind === kind && row.todoIds.includes(todo.id)
    const row = batch.entries.find(match)
    if (!row) {
      setError(batch.unresolved.find(match)?.code ?? 'NOT_FOUND')
      return
    }
    let active = true
    async function locate(path: string[], primaryId:string, revision: number, catalogRevision: string) {
      let entry: HubFolderEntriesReply['entries'][number] | undefined
      for (let i = 0; i < path.length; i++) {
        const parent = await current.current.load(folderId, path.slice(0, i), path[i]!)
        if (!active) return
        const expected = i === path.length - 1 ? kind : 'folder'
        entry = parent?.entries.find(item => item.kind === expected &&
          JSON.stringify(item.relPath) === JSON.stringify(path.slice(0, i + 1)))
        if (!entry) throw { code: parent?.truncated ? 'TRUNCATED' : 'CATALOG_CHANGED' }
      }
      const target = await hubTargetResolve(session, {
        spaceId, projectId, folderId, kind, expectedRevision: revision, selector: { by: 'record', stableId },
      })
      if (!active) return
      if ((target.currentStableId ?? target.stableId) !== primaryId || target.catalogRevision !== catalogRevision ||
          JSON.stringify(target.relPath) !== JSON.stringify(path)) {
        throw { code: 'CATALOG_CHANGED' }
      }
      current.current.onFound(target, entry)
    }
    void locate(row.relPath, row.stableId, batch.revision, batch.catalogRevision).catch(err => {
      if (!active) return
      const code = String(errorCode(err))
      setError(code)
      current.current.onFailure(folderId, code)
    })
    return () => { active = false }
  }, [session, todo, available, batch])
  return !available ? 'UNAVAILABLE' : error
}
