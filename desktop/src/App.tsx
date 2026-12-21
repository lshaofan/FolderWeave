import { useCallback, useEffect, useState } from 'react'
import { handshake, type Host } from './bridge/host'
import { initialWindow, type WindowInitial } from './bridge/layout'
import { getWorkspace, type Workspace } from './bridge/workspace'
import type { ThemePreferencesState } from './bridge/platform'
import {
  applyThemeToDocument,
  loadHostThemePrefs,
  readStoredThemePrefs,
  saveHostThemePrefs,
  saveThemePrefsLocal,
} from './theme/applyTheme'
import { Start } from './Start'
import mark from './mark.svg'

export function App({ language = navigator.language.startsWith('zh') ? 'zh' : 'en', connect = handshake }: {
  language?: 'zh' | 'en'
  connect?: () => Promise<Host>
}) {
  const [host, setHost] = useState<Host | null>(null)
  const [initial, setInitial] = useState<WindowInitial | null>(null)
  const [workspace, setWorkspace] = useState<Workspace | null>(null)
  const [restoreFocus, setRestoreFocus] = useState(false)
  const [failed, setFailed] = useState(false)
  const [attempt, setAttempt] = useState(0)
  const [locale, setLocale] = useState(() => {
    const saved = localStorage.getItem('folderweave.language')
    return saved === 'en' || saved === 'zh' ? saved : language
  })
  const [themePrefs, setThemePrefs] = useState<ThemePreferencesState>(() => readStoredThemePrefs())
  const hasTauriRuntime = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window
  const handleThemeChange = useCallback(
    (next: ThemePreferencesState) => {
      setThemePrefs(next)
      applyThemeToDocument(next)
      saveThemePrefsLocal(next)
      if (hasTauriRuntime) {
        void saveHostThemePrefs(workspace?.session, next)
      }
    },
    [hasTauriRuntime, workspace?.session],
  )
  useEffect(() => {
    applyThemeToDocument(themePrefs)
  }, [themePrefs])
  useEffect(() => {
    if (!workspace?.session || !hasTauriRuntime) return
    let active = true
    void loadHostThemePrefs(workspace.session).then((loaded) => {
      if (!active) return
      setThemePrefs(loaded)
      applyThemeToDocument(loaded)
    })
    return () => {
      active = false
    }
  }, [hasTauriRuntime, workspace?.session])
  const zh = locale === 'zh'
  const changeWorkspace = useCallback((next: Workspace | null) => {
    setRestoreFocus(true)
    setInitial(null)
    setWorkspace(next)
    if (!next) { setHost(null); setAttempt(n => n + 1) }
  }, [])
  useEffect(() => {
    document.documentElement.lang = zh ? 'zh-CN' : 'en'
  }, [zh])
  useEffect(() => {
    let active = true
    connect().then(async value => {
      const space = value.capabilities.includes('workspace') ? await getWorkspace() : null
      if (!active) return
      const view = space && value.capabilities.includes('layout') ? await initialWindow(space.session) : null
      if (active) {
        setInitial(view)
        setWorkspace(space)
        setHost(value)
      }
    }).catch(() => {
      if (active) setFailed(true)
    })
    return () => { active = false }
  }, [attempt, connect])

  if (!host) return <main className="status">
    <img src={mark} width="48" alt="" />
    {failed ? <>
      <p role="alert">{zh ? '无法打开工作空间，请关闭其他织档窗口后重试' : 'Cannot start. Close other FolderWeave windows and retry.'}</p>
      <button onClick={() => { setFailed(false); setAttempt(n => n + 1) }}>{zh ? '重试' : 'Retry'}</button>
    </> : <p role="status">{zh ? '正在启动织档…' : 'Starting FolderWeave…'}</p>}
  </main>

  return <Start restoreFocus={restoreFocus} key={workspace?.session} workspace={workspace} onChange={changeWorkspace}
    host={host} language={locale} initial={initial} themePrefs={themePrefs} onThemeChange={handleThemeChange} toggle={() => {
    const next = zh ? 'en' : 'zh'
    localStorage.setItem('folderweave.language', next)
    setLocale(next)
  }} />
}
