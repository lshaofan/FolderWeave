import { useLayoutEffect, useMemo, useRef, useState } from 'react'
import { errorCode } from '../../bridge/errors'
import type { HubState, HubTodo, HubTodoInput } from '../../bridge/hub'
import { previewSchedule, type ScheduleConflict } from '../../bridge/hubSchedule'
import { taskLabels, message } from './model'

type Props = {
  todo: HubTodo
  state: HubState
  session: string
  epoch: number
  disabled: boolean
  zh: boolean
  onStale: () => void
  onExpired: () => void
}

export function useTaskDates({ todo, state, session, epoch, disabled, zh, onStale, onExpired }: Props) {
  const { revision, spaceId } = state
  const generation = useRef(0)
  const [checking, setChecking] = useState(false)
  const [conflicts, setConflicts] = useState<ScheduleConflict[]>([])
  const [error, setError] = useState('')
  const { labels, linked } = useMemo(() => {
    const siblings = state.todos.filter((t) => t.kind === 'task' && t.projectId === todo.projectId)
    return {
      labels: taskLabels(siblings),
      linked:
        !!todo.projectId &&
        (!!todo.dependencies?.length || siblings.some((t) => t.dependencies?.includes(todo.id))),
    }
  }, [state.todos, todo])
  const reset = () => {
    generation.current++
    setChecking(false)
    setError('')
    setConflicts([])
  }
  useLayoutEffect(() => {
    reset()
    return () => {
      generation.current++
    }
  }, [session, spaceId, revision, epoch, todo.id, disabled])

  // 只预演有关联的日期。通过后仍按原草稿修订一次性保存详情，避免拆成两次写入。
  async function verify({ startDate, dueDate }: HubTodoInput, expectedRevision: number) {
    const ticket = ++generation.current
    setError('')
    setConflicts([])
    setChecking(true)
    try {
      const preview = await previewSchedule(session, {
        spaceId,
        expectedRevision,
        changes: [
          {
            kind: 'todo',
            id: todo.id,
            ...(startDate === undefined ? {} : { startDate }),
            ...(dueDate === undefined ? {} : { dueDate }),
          },
        ],
      })
      if (ticket !== generation.current) return false
      if (
        preview.conflicts.some(
          (c) =>
            !labels.has(c.predecessorId) ||
            !labels.has(c.successorId) ||
            (c.predecessorId !== todo.id && c.successorId !== todo.id),
        )
      )
        throw { code: 'INVALID_PREVIEW' }
      setConflicts(preview.conflicts)
      return preview.conflicts.length === 0
    } catch (err) {
      if (ticket !== generation.current) return false
      const code = errorCode(err)
      if (code === 'STALE_SESSION') onExpired()
      if (code === 'STALE_REVISION') onStale()
      setError(message(code, zh))
      return false
    } finally {
      if (ticket === generation.current) setChecking(false)
    }
  }
  return {
    checking,
    linked,
    verify,
    conflicts,
    error,
    reset,
    title: (id: string) => labels.get(id) ?? (zh ? '暂不可用' : 'Unavailable'),
  }
}
