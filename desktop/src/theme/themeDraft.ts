import type { AppearancePatch } from './applyTheme'

const fields = ['activeTheme', 'followSystem', 'density', 'highContrast', 'reducedMotion'] as const
type Field = typeof fields[number]
type Edit = { id: string; value: AppearancePatch[Field]; durable?: boolean }
export type ThemeDraft = Partial<Record<Field, Edit>>

// 按字段独立存储，其他窗口更新无关字段时不会覆盖这里的待保存记录。
function storageKey(spaceId: string, field: Field) {
  return `folderweave.appearance.pending.${encodeURIComponent(spaceId)}.${field}`
}

export function readThemeDraft(spaceId: string): ThemeDraft {
  const draft: ThemeDraft = {}
  for (const field of fields) {
    try {
      const entry = JSON.parse(localStorage.getItem(storageKey(spaceId, field)) ?? 'null') as Edit | null
      if (entry && typeof entry.id === 'string' && entry.value !== undefined) draft[field] = { ...entry, durable: true }
    } catch { /* 忽略损坏的字段记录 */ }
  }
  return draft
}

export function stageThemeDraft(spaceId: string, patch: AppearancePatch): ThemeDraft {
  const draft: ThemeDraft = {}
  for (const field of fields) {
    if (patch[field] === undefined) continue
    const entry: Edit = { id: crypto.randomUUID(), value: patch[field], durable: true }
    draft[field] = entry
    try { localStorage.setItem(storageKey(spaceId, field), JSON.stringify(entry)) } catch { entry.durable = false }
  }
  return draft
}

export function themeDraftValues(draft: ThemeDraft): AppearancePatch {
  return Object.fromEntries(fields.flatMap(field => draft[field] ? [[field, draft[field].value]] : [])) as AppearancePatch
}

export function matchingThemeDraft(draft: ThemeDraft, latest: ThemeDraft): ThemeDraft {
  return Object.fromEntries(fields.flatMap(field => {
    const entry = draft[field]
    return entry && (latest[field]?.id === entry.id || !entry.durable) ? [[field, entry]] : []
  }))
}

export function clearThemeDraft(spaceId: string, resolved: ThemeDraft) {
  const latest = readThemeDraft(spaceId)
  for (const field of fields) {
    if (!resolved[field] || resolved[field].id !== latest[field]?.id) continue
    try { localStorage.removeItem(storageKey(spaceId, field)) } catch { /* 当前会话继续更新 */ }
  }
}
