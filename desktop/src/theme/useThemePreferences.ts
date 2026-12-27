import { useLayoutEffect, useMemo, useRef, useState } from 'react'
import { errorCode } from '../bridge/errors'
import { getWorkspace, type Workspace } from '../bridge/workspace'
import { createDefaultThemePreferences, type ThemeChange, type ThemePreferencesState } from '../bridge/platform'
import { applyThemeToDocument, loadHostThemePrefs, normalizeThemePrefs, readCachedThemePrefs,
  saveHostThemePrefs, saveThemePrefsLocal } from './applyTheme'
import { clearThemeDraft, matchingThemeDraft, readThemeDraft, stageThemeDraft, themeDraftValues, type ThemeDraft } from './themeDraft'

type SaveStatus = 'local' | 'readonly' | 'pending' | 'saving' | 'unverified' | 'saved'
export type ThemePersistence = { status: SaveStatus; retry: () => void }

type ThemeScope = {
  key: string
  spaceId?: string
  session?: string
  readonly: boolean
  base: ThemePreferencesState
  draft: ThemeDraft
  waiting: ThemeDraft
  host: 'reading' | 'ready' | 'legacy' | 'unverified'
  saving: boolean
  stale: boolean
  localEdited: boolean
  reading: number
}

function scopeKey(spaceId?: string, session?: string, readonly = false) {
  return JSON.stringify([spaceId, session, readonly])
}

function withoutIdenticalEntries(draft: ThemeDraft, resolved: ThemeDraft): ThemeDraft {
  return Object.fromEntries(Object.entries(draft).filter(([field, edit]) =>
    edit.id !== resolved[field as keyof ThemeDraft]?.id))
}

function status(scope: ThemeScope): SaveStatus {
  if (scope.readonly) return 'readonly'
  if (!scope.session || scope.host === 'legacy') return 'local'
  if (scope.saving || (scope.host === 'reading' && Object.keys(scope.waiting).length)) return 'saving'
  if (Object.keys(scope.draft).length) return 'pending'
  return scope.host === 'unverified' ? 'unverified' : 'saved'
}

export function useThemePreferences(workspace: Workspace | null, native: boolean, replaceWorkspace: (next: Workspace) => void) {
  const spaceId = workspace?.activeId
  const session = native ? workspace?.session : undefined
  const readonly = workspace?.mode === 'readOnly'
  const key = scopeKey(spaceId, session, readonly)
  const cached = useMemo(() => readCachedThemePrefs(spaceId), [key])
  const initial = useMemo(() => cached ?? createDefaultThemePreferences(), [cached, key])
  const current = useRef<ThemeScope | undefined>(undefined)
  const resume = useRef<{ key: string; draft: ThemeDraft } | undefined>(undefined)
  const [selected, setSelected] = useState<{ key: string; prefs: ThemePreferencesState; status: SaveStatus }>({ key, prefs: initial, status: 'saved' })
  const prefs = selected.key === key ? selected.prefs : initial
  const active = (scope: ThemeScope) => current.current === scope
  const effective = (scope: ThemeScope) => normalizeThemePrefs({ ...scope.base, ...themeDraftValues(scope.draft) })

  function publish(scope: ThemeScope) {
    if (!active(scope)) return
    const next = effective(scope)
    setSelected({ key: scope.key, prefs: next, status: status(scope) })
    saveThemePrefsLocal(next, scope.spaceId)
  }

  async function persist(scope: ThemeScope) {
    if (!scope.session || scope.spaceId === undefined || scope.readonly || scope.saving || !active(scope) || scope.host !== 'ready') return
    scope.saving = true
    publish(scope)
    try {
      while (active(scope) && Object.keys(scope.waiting).length) {
        const batch = matchingThemeDraft(scope.waiting, readThemeDraft(scope.spaceId))
        scope.waiting = {}
        if (!Object.keys(batch).length) break
        const saved = await saveHostThemePrefs(scope.session, themeDraftValues(batch), () => active(scope))
        if (!active(scope)) return
        if (!saved) {
          scope.host = 'legacy'
          break
        }
        clearThemeDraft(scope.spaceId, batch)
        scope.draft = withoutIdenticalEntries(scope.draft, batch)
        scope.base = { ...saved, installedThemeName: scope.base.installedThemeName }
        publish(scope)
      }
    } catch (error) {
      scope.stale = errorCode(error) === 'STALE_SESSION'
      scope.host = 'unverified'
      scope.waiting = {}
    } finally {
      scope.saving = false
      publish(scope)
    }
  }

  async function load(scope: ThemeScope, retryDraft?: ThemeDraft) {
    if (!scope.session) return
    const reading = ++scope.reading
    const draftAtRead = scope.draft
    const loaded = await loadHostThemePrefs(scope.session)
    if (!active(scope) || reading !== scope.reading) return
    scope.host = loaded ? (loaded.supportsSave ? 'ready' : 'legacy') : 'unverified'
    if (loaded && (!cached || (!scope.readonly && loaded.supportsSave)) && !scope.localEdited) {
      scope.base = { ...loaded.prefs, installedThemeName: scope.base.installedThemeName ?? loaded.prefs.installedThemeName }
    }
    if (loaded?.supportsSave && scope.spaceId !== undefined && !scope.readonly) {
      // 读取只能核对发起时已有的草稿。用户明确提交的字段需要等待写入回执。
      const matching = Object.fromEntries(Object.entries(draftAtRead).filter(([field, edit]) => {
        const key = field as keyof ThemeDraft
        return scope.draft[key]?.id === edit.id && !scope.waiting[key] && !retryDraft?.[key] &&
          loaded.prefs[key] === edit.value
      })) as ThemeDraft
      clearThemeDraft(scope.spaceId, matching)
      scope.draft = withoutIdenticalEntries(scope.draft, matching)
    }
    if (retryDraft && !scope.readonly && scope.spaceId !== undefined && scope.host !== 'legacy') {
      scope.waiting = { ...matchingThemeDraft(retryDraft, readThemeDraft(scope.spaceId)), ...scope.waiting }
      scope.host = 'ready'
    }
    if (scope.host === 'unverified') scope.waiting = {}
    publish(scope)
    void persist(scope)
  }

  useLayoutEffect(() => {
    const scope: ThemeScope = {
      key, spaceId, session, readonly, base: initial,
      draft: session && spaceId !== undefined && !readonly ? readThemeDraft(spaceId) : {}, waiting: {},
      host: session ? 'reading' : 'legacy', saving: false, stale: false, localEdited: false, reading: 0,
    }
    const retryDraft = resume.current?.key === key ? resume.current.draft : undefined
    resume.current = undefined
    current.current = scope
    publish(scope)
    void load(scope, retryDraft)
    return () => { current.current = undefined }
  }, [key, initial])

  useLayoutEffect(() => { applyThemeToDocument(prefs) }, [prefs])

  const change: ThemeChange = patch => {
    const scope = current.current
    if (!scope || scope.key !== key) return
    const { installedThemeName, ...appearance } = patch
    if (installedThemeName !== undefined) scope.base = { ...scope.base, installedThemeName }
    if (scope.readonly || !scope.session || scope.spaceId === undefined || (scope.host === 'legacy' && !Object.keys(scope.draft).length)) {
      scope.localEdited = true
      scope.base = normalizeThemePrefs({ ...effective(scope), ...patch })
    } else {
      // 显式动作的字段以用户本次选择为准，当前窗口的旧显示值可能与宿主不同。
      const draft = stageThemeDraft(scope.spaceId, appearance)
      scope.draft = { ...scope.draft, ...draft }
      if (scope.host === 'ready' || scope.host === 'reading') scope.waiting = { ...scope.waiting, ...draft }
    }
    publish(scope)
    void persist(scope)
  }

  const retry = async () => {
    const scope = current.current
    if (!scope || scope.key !== key || !scope.session || scope.spaceId === undefined || scope.saving || scope.readonly) return
    if (scope.stale) {
      scope.saving = true
      publish(scope)
      try {
        const next = await getWorkspace()
        if (!active(scope)) return
        const nextKey = scopeKey(next.activeId, next.session, next.mode === 'readOnly')
        if (nextKey !== scope.key) {
          if (next.activeId === scope.spaceId) resume.current = { key: nextKey, draft: scope.draft }
          replaceWorkspace(next)
          return
        }
      } catch { return }
      finally { scope.saving = false; publish(scope) }
    }
    const reviewed = matchingThemeDraft(scope.draft, readThemeDraft(scope.spaceId))
    scope.draft = reviewed
    scope.waiting = reviewed
    if (Object.keys(reviewed).length) {
      scope.reading++
      scope.host = 'ready'
      void persist(scope)
    } else {
      scope.host = 'reading'
      void load(scope)
    }
  }

  return { prefs, change, persistence: { status: selected.key === key ? selected.status : 'saved', retry } as ThemePersistence }
}
