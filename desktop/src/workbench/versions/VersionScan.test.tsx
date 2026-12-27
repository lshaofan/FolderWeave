// @vitest-environment jsdom
import { StrictMode } from 'react'
import { act, cleanup, render, screen } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import type { HubState } from '../../bridge/hub'
import { readProjectVersions } from '../../bridge/hubVersions'
import { click, fixture, send } from '../canvasFixture'
import { ProjectVersions } from './ProjectVersions'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
afterEach(() => { cleanup(); send.mockReset() })

const scope = { spaceId: 's', projectId: 'p', expectedRevision: 1 }
type Query = typeof scope & { jobId: string; offset: number; generation?: string }
const file = (stableId: string) => ({ stableId, folderId: 'f1', catalogRevision: 'r', relPath: [stableId + '.pdf'], size: 1, modifiedMs: 10 })
const base = { spaceId: 's', projectId: 'p', revision: 1, generation: 'g', offset: 0, nextOffset: null,
  files: [], groups: [], suggestions: [], unavailable: [] }
const scans = () => send.mock.calls.filter(([cmd]) => cmd === 'hub_versions_read').map(([, args]) => (args as { query: Query }).query)
const stops = () => send.mock.calls.filter(([cmd]) => cmd === 'hub_versions_cancel').map(([, args]) => args)
const progress = (jobId: string, sequence: number, scanned: number, generation = 'g') => ({
  version: 1, session: 'session', spaceId: scope.spaceId, jobId, projectId: scope.projectId, generation, sequence, scanned, state: 'running',
})
const emit = (detail: unknown) => window.dispatchEvent(new CustomEvent('folderweave-versions-progress', { detail }))
function deferred() {
  let resolve!: (value: unknown) => void
  const promise = new Promise<unknown>(r => { resolve = r })
  return { resolve, promise }
}
async function mount(read: (q: Query) => unknown, status: () => unknown = () => null) {
  fixture()
  const state = await send('hub_state_read', {}) as HubState
  send.mockImplementation(async (cmd, args) => {
    if (cmd === 'hub_versions_read') return read((args as { query: Query }).query)
    if (cmd === 'hub_versions_progress') return status()
    if (cmd === 'hub_versions_cancel') return true
    throw new Error(cmd)
  })
  const app = render(<StrictMode><ProjectVersions zh busy={false} blocked={false} readOnly={false} save={vi.fn()} session="session"
    revision={1} spaceId="s" project={state.projects[0]!} epoch={0} onBack={vi.fn()} onStale={vi.fn()} onExpired={vi.fn()} /></StrictMode>)
  await act(async () => {})
  return app
}

it('严格模式一次有效扫描，按总记录数续页，四数组全部汇总后才展示和校验，离开释放已完成扫描', async () => {
  const last = deferred()
  const group = { id: 'g1', name: '文稿', members: ['a', 'b'], timeline: ['a', 'b'], source: 'hub',
    history: [], finalId: 'a', finalAvailable: true, deliveryId: 'a', conflict: false }
  const app = await mount(q => {
    if (q.offset === 0) return { ...base, jobId: q.jobId, files: [file('a'), file('b'), file('c'), file('d')], nextOffset: 4 }
    if (q.offset === 4) return { ...base, jobId: q.jobId, offset: 4, groups: [group],
      suggestions: [{ name: '合同', reasons: ['name'], members: ['c', 'd'] }], nextOffset: 6 }
    return last.promise
  })
  const jobId = scans()[0]!.jobId
  expect(jobId).toMatch(/^[\da-f-]{36}$/)
  expect(scans()).toEqual([{ ...scope, jobId, offset: 0 }, { ...scope, jobId, generation: 'g', offset: 4 },
    { ...scope, jobId, generation: 'g', offset: 6 }])
  expect(screen.queryByText('核对建议')).toBeNull()
  expect(screen.queryByText('手动组版')).toBeNull()
  await act(async () => { last.resolve({ ...base, jobId, offset: 6, unavailable: [{ folderId: 'f2', code: 'VOLUME_OFFLINE' }] }) })
  expect(screen.getByText('核对建议')).toBeTruthy()
  expect(screen.getByText(/目录离线/)).toBeTruthy()
  expect(screen.getByText('定稿 · f1 / a.pdf')).toBeTruthy()
  expect(stops()).toHaveLength(0)
  app.unmount()
  expect(stops()).toEqual([{ session: 'session', version: 1, jobId }])
})

it('扫描进度按序递增，跳号查当前代，取消后不再续页且刷新使用新任务', async () => {
  const first = deferred()
  const second = deferred()
  const sync = deferred()
  await mount(() => scans().length === 1 ? first.promise : second.promise, () => sync.promise)
  const { jobId } = scans()[0]!
  await act(async () => {
    emit({ ...progress(jobId, 1, 999), spaceId: 'other' })
    emit({ ...progress(jobId, 1, 999), session: 'old' })
    emit({ ...progress(jobId, 1, 999), version: 2 })
    emit({ ...progress(jobId, 1, 999), projectId: 'foreign' })
  })
  expect(document.body.textContent).not.toContain('999 项')
  await act(async () => { emit(progress(jobId, 1, 10)); emit(progress(jobId, 2, 999, 'old')); emit(progress(jobId, 3, 50)) })
  expect(send.mock.calls.filter(([cmd]) => cmd === 'hub_versions_progress')).toEqual([
    ['hub_versions_progress', { version: 1, session: 'session', jobId }],
  ])
  await act(async () => { sync.resolve(progress(jobId, 4, 60)); emit(progress(jobId, 1, 10)) })
  expect(screen.getByText(/已扫描 60 项/)).toBeTruthy()
  click('取消扫描')
  expect(stops()).toEqual([{ session: 'session', version: 1, jobId }])
  expect(screen.getByText(/扫描已取消/)).toBeTruthy()
  await act(async () => { click('刷新版本') })
  const next = scans()[1]!.jobId
  expect(next).not.toBe(jobId)
  await act(async () => {
    first.resolve({ ...base, jobId, files: [file('过期文件')], nextOffset: 1 })
    emit(progress(jobId, 5, 888))
    emit(progress(next, 1, 5))
  })
  expect(screen.getByText(/已扫描 5 项/)).toBeTruthy()
  expect(document.body.innerHTML).not.toMatch(/过期文件|888 项/)
  expect(scans()).toHaveLength(2)
  await act(async () => { second.resolve({ ...base, jobId: next }) })
  expect(screen.getByText('手动组版')).toBeTruthy()
})

it.each(['TASK_LIMIT', 'CATALOG_LIMIT', 'CANCELLED'] as const)('扫描错误 %s 可重新开始，不回显异常路径', async code => {
  await mount(q => {
    if (scans().length === 1) throw { code, message: '/private/合同' }
    return { ...base, jobId: q.jobId }
  })
  expect(screen.getByText(({ TASK_LIMIT: /扫描任务已达上限/, CATALOG_LIMIT: /目录内容超出扫描上限/, CANCELLED: /扫描已取消/ })[code])).toBeTruthy()
  expect(document.body.innerHTML).not.toContain('/private/合同')
  await act(async () => { click('刷新版本') })
  expect(screen.getByText('手动组版')).toBeTruthy()
})

it.each(['generation', 'offset', 'jobId', 'duplicate', 'overflow'])('分页 %s 不一致拒绝整批', async kind => {
  const query = { ...scope, jobId: 'job' }
  send.mockResolvedValueOnce({ ...base, jobId: 'job', files: [file('a')], nextOffset: 1 })
  send.mockResolvedValueOnce({ ...base, jobId: 'job', offset: 1, files: [file('b')],
    ...({ generation: { generation: 'stale' }, offset: { offset: 8 }, jobId: { jobId: 'other' },
      duplicate: { files: [file('a')] }, overflow: { files: Array.from({ length: 201 }, (_, n) => file(String(n))) } })[kind] })
  await expect(readProjectVersions('session', query)).rejects.toMatchObject({ code: 'IDENTITY_CHANGED' })
})

it('刷新先等宿主记住取消的旧任务号，再启动新任务，旧回执不能复活', async () => {
  const old = deferred()
  await mount(q => scans().length === 1 ? old.promise : { ...base, jobId: q.jobId })
  const { jobId } = scans()[0]!
  const cancelled = deferred()
  send.mockReturnValueOnce(cancelled.promise)
  await act(async () => { click('刷新版本') })
  expect(scans()).toHaveLength(1)
  await act(async () => { cancelled.resolve(false) })
  expect(scans()[1]!.jobId).not.toBe(jobId)
  expect(stops()).toHaveLength(1)
  await act(async () => { old.resolve({ ...base, jobId, files: [file('过期文件')] }) })
  expect(stops()).toEqual([{ session: 'session', version: 1, jobId }])
  expect(document.body.innerHTML).not.toContain('过期文件')
  expect(screen.getByText('手动组版')).toBeTruthy()
})
