// @vitest-environment jsdom
import { useRef, useState } from 'react'
import { act, renderHook } from '@testing-library/react'
import { expect, it, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import { createDefaultHubState, type HubPrefs, type HubWriteGuard } from '../bridge/hub'
import { useWorkspacePreferences } from './useWorkspacePreferences'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))

it('收到保存回执后可立即继续修改，无需等 React 提交下一帧', async () => {
  let stored = { ...createDefaultHubState('space'), revision: 3 }
  const initial = stored
  const requests: HubWriteGuard[] = []
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command !== 'hub_prefs_save') return stored
    const { guard, prefs } = args as { guard: HubWriteGuard; prefs: HubPrefs }
    requests.push(guard)
    if (guard.expectedRevision !== stored.revision) throw { code: 'STALE_REVISION' }
    stored = { ...stored, prefs, revision: stored.revision + 1 }
    return stored
  })
  const { result } = renderHook(() => {
    const [state, setState] = useState(initial)
    return useWorkspacePreferences({
      session: 'session', state, epoch: 0, verified: true, rootsEpoch: useRef(0), saving: useRef(false),
      publish: setState, report: vi.fn(), refreshFailed: vi.fn(),
    })
  })
  await act(async () => {
    expect(await result.current.save(prefs => ({ ...prefs, sidebarShowTodos: false }))).toBe(true)
    expect(await result.current.save(prefs => ({ ...prefs, sidebarShowKnowledge: false }))).toBe(true)
  })
  expect(requests.map(guard => guard.expectedRevision)).toEqual([3, 4])
  expect(stored.prefs).toMatchObject({ sidebarShowTodos: false, sidebarShowKnowledge: false })
})
