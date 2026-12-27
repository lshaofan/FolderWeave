// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest'
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { Profiler } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { App } from './App'
import { createDefaultHubState } from './bridge/hub'
import { createDefaultThemePreferences } from './bridge/platform'
import { readThemeDraft, stageThemeDraft } from './theme/themeDraft'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
const send = vi.mocked(invoke)

afterEach(() => {
  cleanup()
  vi.unstubAllGlobals()
  send.mockReset()
  localStorage.clear()
})

const connect = async () => ({ protocol: 1 as const, version: '0.1.0-alpha.1', capabilities: ['sample'] })

const connectHub = async () => ({ ...await connect(), capabilities: ['workspace', 'hub'] })
function nativeThemeHost() {
  vi.stubGlobal('__TAURI_INTERNALS__', {})
  const { installedThemeName: _localOnly, ...theme } = createDefaultThemePreferences()
  type StoredPrefs = typeof theme & { version: number; globalShortcutsEnabled: boolean; contextMenuEnabled: boolean; localAiEnabled: boolean }
  const stored: Record<'a' | 'b', StoredPrefs> = {
    a: { version: 1, ...theme, globalShortcutsEnabled: true, contextMenuEnabled: false, localAiEnabled: true },
    b: { version: 1, ...theme, activeTheme: 'song_qing' as const, followSystem: false, density: 'relaxed' as const,
      globalShortcutsEnabled: false, contextMenuEnabled: true, localAiEnabled: false },
  }
  let activeId: 'a' | 'b' = 'a'
  let revision = 1
  const seen: (typeof stored.a)[] = []
  const patches: Partial<typeof theme>[] = []
  const delays: { read?: () => Promise<void>; save?: () => Promise<void>; readonly?: boolean } = {}
  const workspace = () => ({ activeId, session: `${activeId}-${revision}`, mode: delays.readonly ? 'readOnly' : 'organize',
    spaces: [{ id: 'a', name: '甲空间' }, { id: 'b', name: '乙空间' }] })
  send.mockImplementation(async (cmd, args) => {
    if (cmd === 'workspace_current') return workspace()
    if (cmd === 'workspace_switch') {
      activeId = (args as { id: 'a' | 'b' }).id
      revision++
      return workspace()
    }
    if (cmd === 'hub_state_read') return createDefaultHubState(activeId)
    if (cmd === 'platform_prefs_read') {
      expect(args).toEqual({ version: 1, session: workspace().session })
      const captured = { ...stored[activeId] }
      await delays.read?.()
      return captured
    }
    if (cmd === 'platform_prefs_save') {
      const { prefs, session } = args as { prefs: typeof stored.a; session: string }
      if (session !== workspace().session || Object.keys(prefs).sort().join() !== Object.keys(stored.a).sort().join()) throw { code: 'INVALID_INPUT' }
      expect(args).toEqual({ version: 1, session, prefs })
      const space = activeId
      seen.push(prefs)
      await delays.save?.()
      stored[space] = prefs
      return prefs
    }
    if (cmd === 'platform_appearance_patch') {
      const { patch, session } = args as { patch: Partial<typeof theme>; session: string }
      expect(args).toEqual({ version: 1, session, patch })
      if (session !== workspace().session) throw { code: 'STALE_SESSION' }
      if (delays.readonly) throw { code: 'READ_ONLY' }
      const space = activeId
      patches.push(patch)
      await delays.save?.()
      stored[space] = { ...stored[space], ...patch }
      seen.push(stored[space])
      return stored[space]
    }
    return null
  })
  return { stored, seen, patches, delays, expire: () => { revision++ } }
}

async function appearance() {
  fireEvent.click(await screen.findByRole('button', { name: '设置' }))
  const nav = screen.getByRole('navigation', { name: '设置导航' })
  fireEvent.click(within(nav).getByRole('button', { name: '外观' }))
}

it('原生外观按完整偏好保存，重开与同进程切空间均读取各自主题和密度', async () => {
  const { seen, patches } = nativeThemeHost()
  const app = render(<App language="zh" connect={connectHub} />)
  await appearance()
  fireEvent.click(screen.getByRole('button', { name: '墨夜' }))
  fireEvent.click(screen.getByRole('button', { name: /紧凑/ }))
  await waitFor(() => expect(seen.at(-1)).toMatchObject({ activeTheme: 'mo_ye', followSystem: false, density: 'compact',
    globalShortcutsEnabled: true, contextMenuEnabled: false, localAiEnabled: true }))
  expect(patches).toEqual([{ activeTheme: 'mo_ye', followSystem: false }, { density: 'compact' }])
  app.unmount()
  localStorage.clear()
  render(<App language="zh" connect={connectHub} />)
  const root = document.documentElement
  await waitFor(() => expect(root.getAttribute('data-theme')).toBe('mo_ye'))
  expect(root.getAttribute('data-density')).toBe('compact')
  fireEvent.click(screen.getByRole('button', { name: '甲空间' }))
  fireEvent.click(screen.getByRole('button', { name: '乙空间' }))
  await waitFor(() => expect(root.getAttribute('data-theme')).toBe('song_qing'))
  expect(root.getAttribute('data-density')).toBe('relaxed')
  await appearance()
  fireEvent.click(screen.getByRole('button', { name: '恢复默认外观' }))
  await waitFor(() => expect(seen.at(-1)).toMatchObject({ activeTheme: 'su_bai', followSystem: true, density: 'comfortable',
    globalShortcutsEnabled: false, contextMenuEnabled: true, localAiEnabled: false }))
  fireEvent.click(screen.getByRole('button', { name: '乙空间' }))
  fireEvent.click(screen.getByRole('button', { name: '甲空间' }))
  await waitFor(() => expect(root.getAttribute('data-theme')).toBe('mo_ye'))
  expect(root.getAttribute('data-density')).toBe('compact')
})

it('初读和保存的迟到回执不覆盖连续编辑，单空间按顺序写', async () => {
  const { stored, seen, patches, delays } = nativeThemeHost()
  stored.a.density = 'relaxed'
  let readDone: (() => void) | undefined
  let saveDone: (() => void) | undefined
  delays.read = () => new Promise<void>(done => { delays.read = undefined; readDone = done })
  delays.save = () => new Promise<void>(done => { delays.save = undefined; saveDone = done })
  render(<App language="zh" connect={connectHub} />)
  await appearance()
  fireEvent.click(screen.getByRole('button', { name: '纸墨' }))
  expect(document.documentElement.getAttribute('data-theme')).toBe('zhi_mo')
  expect(seen).toHaveLength(0)
  await act(async () => readDone?.())
  await waitFor(() => expect(patches).toHaveLength(1))
  expect(document.documentElement.getAttribute('data-theme')).toBe('zhi_mo')
  expect(document.documentElement.getAttribute('data-density')).toBe('relaxed')
  fireEvent.click(screen.getByRole('button', { name: '松青' }))
  fireEvent.click(screen.getByRole('button', { name: /紧凑/ }))
  expect(patches).toHaveLength(1)
  await act(async () => {
    await send('platform_appearance_patch', { version: 1, session: 'a-1', patch: { highContrast: true } })
  })
  await act(async () => saveDone?.())
  await waitFor(() => expect(seen).toHaveLength(3))
  expect(seen[2]).toMatchObject({ activeTheme: 'song_qing', density: 'compact', contextMenuEnabled: false, localAiEnabled: true, highContrast: true })
  expect(document.documentElement.getAttribute('data-theme')).toBe('song_qing')
  expect(document.documentElement.getAttribute('data-density')).toBe('compact')
})

it('初读期间的旧主题快照不会吞掉用户显式关闭跟随系统', async () => {
  const { stored, patches, delays } = nativeThemeHost()
  stored.a.activeTheme = 'zhi_mo'
  stored.a.followSystem = false
  let finishRead: (() => void) | undefined
  delays.read = () => new Promise<void>(done => { delays.read = undefined; finishRead = done })
  render(<App language="zh" connect={connectHub} />)
  await appearance()
  await act(async () => {
    await send('platform_appearance_patch', { version: 1, session: 'a-1', patch: { followSystem: true } })
  })
  fireEvent.click(screen.getByRole('button', { name: '松青' }))
  await act(async () => finishRead?.())
  await waitFor(() => expect(stored.a.activeTheme).toBe('song_qing'))
  expect(patches).toEqual([{ followSystem: true }, { activeTheme: 'song_qing', followSystem: false }])
  expect(stored.a.followSystem).toBe(false)
})

it('当前宿主已保存初读前相同的草稿时，只清理该草稿', async () => {
  const { patches } = nativeThemeHost()
  stageThemeDraft('a', { density: 'comfortable', highContrast: true })
  render(<App language="zh" connect={connectHub} />)
  await appearance()
  await waitFor(() => expect(readThemeDraft('a')).not.toHaveProperty('density'))
  expect(readThemeDraft('a')).toHaveProperty('highContrast.value', true)
  expect(document.documentElement.getAttribute('data-high-contrast')).toBe('true')
  expect(patches).toHaveLength(0)
})

it('初读挂起时切空间并切回，保留原空间的修改且只在确认后重试', async () => {
  const { stored, seen, delays } = nativeThemeHost()
  let readDone: (() => void) | undefined
  delays.read = () => new Promise<void>(done => { delays.read = undefined; readDone = done })
  render(<App language="zh" connect={connectHub} />)
  await appearance()
  fireEvent.click(screen.getByRole('button', { name: '墨夜' }))
  await waitFor(() => expect(readDone).toBeTypeOf('function'))
  fireEvent.click(screen.getByRole('button', { name: '甲空间' }))
  fireEvent.click(screen.getByRole('button', { name: '乙空间' }))
  await waitFor(() => expect(document.documentElement.getAttribute('data-theme')).toBe('song_qing'))
  await act(async () => readDone?.())
  expect(seen).toHaveLength(0)
  expect(stored.a.activeTheme).toBe('su_bai')
  expect(document.documentElement.getAttribute('data-theme')).toBe('song_qing')
  expect(document.documentElement.getAttribute('data-density')).toBe('relaxed')
  fireEvent.click(screen.getByRole('button', { name: '乙空间' }))
  fireEvent.click(screen.getByRole('button', { name: '甲空间' }))
  await screen.findByRole('button', { name: '甲空间' })
  await appearance()
  expect(document.documentElement.getAttribute('data-theme')).toBe('mo_ye')
  expect(seen).toHaveLength(0)
  fireEvent.click(await screen.findByRole('button', { name: '重试保存外观' }))
  await waitFor(() => expect(stored.a.activeTheme).toBe('mo_ye'))
})

it('读取失败保留本机预览，重试遇会话过期后只在原空间新会话提交', async () => {
  const { stored, patches, delays, expire } = nativeThemeHost()
  delays.read = async () => { throw { code: 'STORAGE_ERROR' } }
  render(<App language="zh" connect={connectHub} />)
  await appearance()
  fireEvent.click(screen.getByRole('button', { name: '纸墨' }))
  expect(document.documentElement.getAttribute('data-theme')).toBe('zhi_mo')
  expect(patches).toHaveLength(0)
  expire()
  delays.read = undefined
  fireEvent.click(await screen.findByRole('button', { name: '重试保存外观' }))
  await waitFor(() => expect(send).toHaveBeenCalledWith('platform_appearance_patch',
    { version: 1, session: 'a-1', patch: { activeTheme: 'zhi_mo', followSystem: false } }))
  fireEvent.click(await screen.findByRole('button', { name: '重试保存外观' }))
  await waitFor(() => expect(stored.a.activeTheme).toBe('zhi_mo'))
  expect(send).toHaveBeenCalledWith('platform_appearance_patch',
    { version: 1, session: 'a-2', patch: { activeTheme: 'zhi_mo', followSystem: false } })
  expect(patches).toHaveLength(1)
})

it('过期重试等待新会话读取时，合并新增字段并以最新的同字段编辑为准', async () => {
  const { stored, patches, delays, expire } = nativeThemeHost()
  delays.read = async () => { throw { code: 'STORAGE_ERROR' } }
  render(<App language="zh" connect={connectHub} />)
  await appearance()
  fireEvent.click(screen.getByRole('button', { name: '纸墨' }))
  expire()
  fireEvent.click(await screen.findByRole('button', { name: '重试保存外观' }))
  await waitFor(() => expect(send).toHaveBeenCalledWith('platform_appearance_patch',
    { version: 1, session: 'a-1', patch: { activeTheme: 'zhi_mo', followSystem: false } }))

  let finishRead: (() => void) | undefined
  delays.read = () => new Promise<void>(done => { delays.read = undefined; finishRead = done })
  fireEvent.click(await screen.findByRole('button', { name: '重试保存外观' }))
  await waitFor(() => expect(finishRead).toBeTypeOf('function'))
  await appearance()
  fireEvent.click(screen.getByRole('button', { name: '墨夜' }))
  fireEvent.click(screen.getByRole('button', { name: /紧凑/ }))
  await act(async () => finishRead?.())
  await waitFor(() => expect(stored.a).toMatchObject({ activeTheme: 'mo_ye', density: 'compact', followSystem: false }))
  expect(patches).toEqual([{ activeTheme: 'mo_ye', density: 'compact', followSystem: false }])
})

it('等待过期重试时打开高对比度，原待保存的紧凑密度也会写入新会话', async () => {
  const { stored, patches, delays, expire } = nativeThemeHost()
  render(<App language="zh" connect={connectHub} />)
  await appearance()
  expire()
  fireEvent.click(screen.getByRole('button', { name: /紧凑/ }))
  await waitFor(() => expect(send).toHaveBeenCalledWith('platform_appearance_patch',
    { version: 1, session: 'a-1', patch: { density: 'compact' } }))

  let finishRead: (() => void) | undefined
  delays.read = () => new Promise<void>(done => { delays.read = undefined; finishRead = done })
  fireEvent.click(await screen.findByRole('button', { name: '重试保存外观' }))
  await waitFor(() => expect(finishRead).toBeTypeOf('function'))
  await appearance()
  fireEvent.click(screen.getByRole('checkbox', { name: /高对比度/ }))
  await act(async () => finishRead?.())
  await waitFor(() => expect(stored.a).toMatchObject({ density: 'compact', highContrast: true }))
  expect(patches).toEqual([{ density: 'compact', highContrast: true }])
  expect(send).toHaveBeenCalledWith('platform_appearance_patch',
    { version: 1, session: 'a-2', patch: { density: 'compact', highContrast: true } })
})

it('保存失败后重开仍保留预览，显式重试只提交失败的字段', async () => {
  const { stored, patches, delays } = nativeThemeHost()
  delays.save = async () => { throw { code: 'STORAGE_ERROR' } }
  const app = render(<App language="zh" connect={connectHub} />)
  await appearance()
  fireEvent.click(screen.getByRole('button', { name: /紧凑/ }))
  await screen.findByRole('button', { name: '重试保存外观' })
  app.unmount()
  delays.save = undefined
  stored.a.highContrast = true
  render(<App language="zh" connect={connectHub} />)
  await appearance()
  expect(document.documentElement.getAttribute('data-density')).toBe('compact')
  expect(patches).toEqual([{ density: 'compact' }])
  fireEvent.click(await screen.findByRole('button', { name: '重试保存外观' }))
  await waitFor(() => expect(stored.a.density).toBe('compact'))
  expect(patches).toEqual([{ density: 'compact' }, { density: 'compact' }])
  expect(stored.a.highContrast).toBe(true)
})

it('旧窗口的重试不会重放已被另一窗口替换的字段', async () => {
  const { patches, delays } = nativeThemeHost()
  delays.save = async () => { throw { code: 'STORAGE_ERROR' } }
  render(<App language="zh" connect={connectHub} />)
  await appearance()
  fireEvent.click(screen.getByRole('button', { name: /紧凑/ }))
  const retry = await screen.findByRole('button', { name: '重试保存外观' })
  const replacement = stageThemeDraft('a', { density: 'relaxed' })
  delays.save = undefined
  fireEvent.click(retry)
  await waitFor(() => expect(document.documentElement.getAttribute('data-density')).toBe('comfortable'))
  expect(patches).toEqual([{ density: 'compact' }])
  expect(readThemeDraft('a')).toEqual(replacement)
})

it('显式选择主题和恢复默认覆盖另一窗口对同一组设置的改动', async () => {
  const { stored, patches } = nativeThemeHost()
  stored.a.activeTheme = 'zhi_mo'
  stored.a.followSystem = false
  render(<App language="zh" connect={connectHub} />)
  await appearance()
  await waitFor(() => expect(document.documentElement.getAttribute('data-theme')).toBe('zhi_mo'))

  stored.a.followSystem = true
  fireEvent.click(screen.getByRole('button', { name: '松青' }))
  await waitFor(() => expect(stored.a.activeTheme).toBe('song_qing'))
  expect(patches[0]).toEqual({ activeTheme: 'song_qing', followSystem: false })
  expect(stored.a.followSystem).toBe(false)

  stored.a.highContrast = true
  stored.a.density = 'relaxed'
  fireEvent.click(screen.getByRole('button', { name: '恢复默认外观' }))
  await waitFor(() => expect(stored.a.activeTheme).toBe('su_bai'))
  expect(patches[1]).toEqual({
    activeTheme: 'su_bai', followSystem: true, density: 'comfortable', highContrast: false, reducedMotion: false,
  })
  expect(stored.a).toMatchObject({ highContrast: false, density: 'comfortable', globalShortcutsEnabled: true })
})

it('只读空间说明外观仅保存在本机，无宿主写入', async () => {
  const { patches, delays } = nativeThemeHost()
  delays.readonly = true
  render(<App language="zh" connect={connectHub} />)
  await appearance()
  expect(screen.getByText('只读工作区的外观更改仅保存在本机。')).toBeTruthy()
  fireEvent.click(screen.getByRole('button', { name: '纸墨' }))
  expect(document.documentElement.getAttribute('data-theme')).toBe('zhi_mo')
  expect(patches).toHaveLength(0)
})

it('旧宿主仅返回主题时，重开保留本机外观，且不写入缺少其他字段的偏好', async () => {
  nativeThemeHost()
  const previous = send.getMockImplementation()!
  send.mockImplementation(async (cmd, args) => cmd === 'platform_prefs_read'
    ? { version: 1, themePreferences: createDefaultThemePreferences() }
    : previous(cmd, args))
  const first = render(<App language="zh" connect={connectHub} />)
  await appearance()
  fireEvent.click(screen.getByRole('button', { name: '纸墨' }))
  fireEvent.click(screen.getByRole('button', { name: /宽松/ }))
  first.unmount()
  render(<App language="zh" connect={connectHub} />)
  await screen.findByRole('button', { name: '甲空间' })
  expect(document.documentElement.getAttribute('data-theme')).toBe('zhi_mo')
  expect(document.documentElement.getAttribute('data-density')).toBe('relaxed')
  expect(send.mock.calls.some(([command]) => command === 'platform_prefs_save')).toBe(false)
})

it('does not expose the native error and retries a failed connection', async () => {
  let failed = true
  render(<App language="zh" connect={() => failed ? Promise.reject(new Error('/private/path')) : connect()} />)
  expect((await screen.findByRole('alert')).textContent).not.toContain('/private/path')
  failed = false
  fireEvent.click(screen.getByText('重试'))
  expect(await screen.findByText('体验示例')).toBeDefined()
})

it('allows keyboard navigation, isolated sample edits and reset', async () => {
  render(<App language="zh" connect={connect} />)
  const first = await screen.findByText('打开文件夹')
  const button = first.closest('button')!
  button.focus()
  fireEvent.keyDown(button, { key: 'End' })
  expect(document.activeElement?.textContent).toContain('体验示例')
  fireEvent.click(screen.getByText('体验示例'))
  const note = screen.getByRole('textbox') as HTMLTextAreaElement
  const original = note.value
  fireEvent.change(note, { target: { value: '临时编辑' } })
  expect(note.value).toBe('临时编辑')
  fireEvent.click(screen.getByText('重置示例'))
  expect(note.value).toBe(original)
})

it('retains the explicit language after restart', async () => {
  const view = render(<App language="zh" connect={connect} />)
  fireEvent.click(await screen.findByText('English'))
  view.unmount()
  render(<App language="zh" connect={connect} />)
  expect(await screen.findByText('Explore sample')).toBeDefined()
})

it('skips the introduction across launches and can return to it', async () => {
  const view = render(<App language="zh" connect={connect} />)
  fireEvent.click(await screen.findByText('跳过引导'))
  view.unmount()
  render(<App language="zh" connect={connect} />)
  expect(await screen.findByText('工作台')).toBeDefined()
  fireEvent.click(screen.getByText('显示引导'))
  expect(screen.getByText('欢迎使用织档')).toBeDefined()
})

it('keeps unavailable actions inert and does not activate a missing sample', async () => {
  render(<App language="zh" connect={async () => ({ ...await connect(), capabilities: [] })} />)
  fireEvent.click(await screen.findByText('打开文件夹'))
  fireEvent.click(screen.getByText('体验示例'))
  expect(screen.queryByRole('textbox')).toBeNull()
})

it.each(['体验示例', '装修预算'])('restores focus to %s on return', async label => {
  render(<App language="zh" connect={connect} />)
  fireEvent.click(await screen.findByText(label))
  fireEvent.click(screen.getByText('返回'))
  expect(document.activeElement).toBe(screen.getByText(label).closest('button'))
})

it('keeps five examples independent, resets only the current one and forgets edits on restart', async () => {
  const first = render(<App language="zh" connect={connect} />)
  fireEvent.click(await screen.findByText('体验示例'))
  const list = screen.getByRole('combobox', { name:'示例项目' }) as HTMLSelectElement
  expect([...list.options].map(option => option.text)).toEqual(['新居改造','软件开发','毕业论文','客户合同','个人整理'])
  const note = screen.getByRole('textbox') as HTMLTextAreaElement
  const original = note.value
  fireEvent.change(note, { target: { value: '装修草稿' } })
  fireEvent.change(list, { target: { value: '2' } })
  expect(note.value).not.toBe('装修草稿')
  const thesis = note.value
  fireEvent.change(note, { target: { value: '论文草稿' } })
  fireEvent.click(screen.getByText('重置示例'))
  expect(note.value).toBe(thesis)
  fireEvent.change(list, { target: { value: '0' } })
  expect(note.value).toBe('装修草稿')
  first.unmount()
  render(<App language="zh" connect={connect} />)
  fireEvent.click(await screen.findByText('体验示例'))
  expect((screen.getByRole('textbox') as HTMLTextAreaElement).value).toBe(original)
})


it('示例入口刚显示就打开，返回仍聚焦原叶子', async () => {
  let opened = false
  render(<Profiler id="sample" onRender={() => {
    if (opened) return
    const button = screen.queryByText('装修预算')?.closest('button')
    if (!button) return
    opened = true
    button.click()
  }}><App language="zh" connect={connect} /></Profiler>)
  fireEvent.click(await screen.findByText('返回'))
  expect(document.activeElement).toBe(screen.getByText('装修预算').closest('button'))
})
