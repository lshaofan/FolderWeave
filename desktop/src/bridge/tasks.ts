import { invoke } from '@tauri-apps/api/core'

const version = 1

export type ResourceMode = 'economy' | 'balanced' | 'performance'
export type TaskStatus = 'queued' | 'running' | 'paused' | 'completed' | 'failed' | 'cancelled'
export type TaskPriority = 'low' | 'normal' | 'high'
export type TaskAction = 'pause' | 'resume' | 'cancel' | 'retry' | 'raise' | 'lower'
type ScanIntent = 'started' | 'cancelled'
const intentEvent = 'folderweave-scan-intent'
export type ScanTask = {
  version: 1
  id: string
  revision: string
  status: TaskStatus
  priority: TaskPriority
  scanned: number
  remaining: number | null
  filesPerSecond: number
  error: string | null
}

export type TaskView = {
  version: 1
  revision: string
  mode: ResourceMode
  effectiveMode: ResourceMode
  lowBattery: boolean
  lowDisk: boolean
  concurrency: number
  tasks: ScanTask[]
}

async function checkVersion<T extends { version: 1 }>(response: Promise<T>) {
  const view = await response
  if (view?.version !== version) throw { code: 'UNSUPPORTED_VERSION' }
  return view
}

async function checkSnapshot(response: Promise<TaskView>) {
  const view = await checkVersion(response)
  if (view.tasks.some(task => task?.version !== version)) throw { code: 'UNSUPPORTED_VERSION' }
  return view
}

export function readTasks(session: string, cursor?: string) {
  return checkSnapshot(invoke<TaskView>('tasks_list', { version, session, cursor }))
}

export function watchTaskProgress(cursor: string, changed: (sequence: bigint) => void) {
  const name = 'folderweave-task-progress'
  const notify = (event: Event) => {
    const progress = (event as CustomEvent).detail
    if (progress?.version !== version || progress.cursor !== cursor ||
        typeof progress.sequence !== 'string' || !/^\d{1,20}$/.test(progress.sequence)) return
    changed(BigInt(progress.sequence))
  }
  window.addEventListener(name, notify)
  return () => window.removeEventListener(name, notify)
}

export function requestTasksExit(session: string, cursor: string | undefined, confirmed: boolean) {
  return checkVersion(invoke<{ version: 1; active: number }>('tasks_exit', { version, session, cursor, confirmed }))
}

function announceScan(session: string, cursor: string, kind: ScanIntent, { revision }: ScanTask) {
  window.dispatchEvent(new CustomEvent(intentEvent, { detail: { session, cursor, kind, revision } }))
}

export function watchScanIntent(session: string, cursor: string, changed: (intent: ScanIntent, revision: bigint) => void) {
  const notify = (event: Event) => {
    const detail = (event as CustomEvent).detail
    if (detail?.session !== session || detail.cursor !== cursor ||
        (detail.kind !== 'started' && detail.kind !== 'cancelled') ||
        typeof detail.revision !== 'string' || !/^\d{1,20}$/.test(detail.revision)) return
    changed(detail.kind, BigInt(detail.revision))
  }
  window.addEventListener(intentEvent, notify)
  return () => window.removeEventListener(intentEvent, notify)
}

export async function startScan(session: string, cursor: string) {
  const task = await checkVersion(invoke<ScanTask>('tasks_start', { version, session, cursor }))
  if (task.status !== 'cancelled') announceScan(session, cursor, 'started', task)
  return task
}

export async function controlTask(session: string, cursor: string, { id, revision }: ScanTask, action: TaskAction) {
  const task = await checkVersion(invoke<ScanTask>('tasks_control', { version, session, cursor, id, revision, action }))
  if (action === 'cancel' && task.status === 'cancelled') announceScan(session, cursor, 'cancelled', task)
  if (action === 'retry') announceScan(session, cursor, 'started', task)
  return task
}

export function setTaskMode(session: string, cursor: string | undefined, mode: ResourceMode) {
  return checkSnapshot(invoke<TaskView>('tasks_set_mode', { version, session, cursor, mode }))
}

export function requestWindowClose(session: string) {
  return invoke<void>('tasks_request_close', { version, session })
}

export function requestTasksQuit(session: string, token: string) {
  return invoke<void>('tasks_request_quit', { version, session, token })
}
