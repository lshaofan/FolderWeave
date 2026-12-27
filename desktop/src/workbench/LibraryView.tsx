import { StandardTracking } from './library/StandardTracking'
import { StandardsCatalog } from './library/StandardsCatalog'
import { DirectoryImport } from './library/DirectoryImport'
import { LibraryFiles } from './library/LibraryFiles'
import type { LibrarySave } from '../bridge/libraryImport'
import { hubLibraryItemDelete, hubLibraryItemUpsert } from '../bridge/hub'
import { type SearchSelection } from './SearchNavigation'
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import {
  Book,
  FileText,
  Folder,
  FolderOpen,
  Image,
  Layout,
  Package,
  Paperclip,
  Plus,
  Search,
  Sparkles,
  Trash2,
  X,
} from 'lucide-react'
import type {
  HubLibraryItem,
  HubLibraryType,
  HubLibraryTypeInput,
  HubLibraryValidity,
  HubProject,
  HubState,
} from '../bridge/hub'

export type LibraryViewProps = {
  selection?: SearchSelection
  state: HubState
  readOnly: boolean
  language: 'zh' | 'en'
  onUpsertType: (input: HubLibraryTypeInput) => Promise<void>
  session: string
  epoch: number
  save: LibrarySave
  busy: boolean
  expired: () => void
  stale: () => void
  onAttachFile: (itemId: string) => Promise<void>
  onOpenProject: (projectId: string) => void
  onOpenKnowledge: (id: string) => void
  onSeedSamples: () => Promise<void>
}

const VALIDITY_META: Record<
  HubLibraryValidity,
  { zh: string; en: string; color: string; bg: string }
> = {
  unverified: {
    zh: '未核验',
    en: 'Unverified',
    color: 'var(--muted)',
    bg: 'var(--hover)',
  },
  effective: {
    zh: '现行有效',
    en: 'Effective',
    color: 'var(--success)',
    bg: 'color-mix(in srgb, var(--success) 14%, transparent)',
  },
  upcoming: {
    zh: '待实施', en: 'Upcoming', color: 'var(--accent)', bg: 'var(--selected)',
  },
  superseded: {
    zh: '已被替代',
    en: 'Superseded',
    color: 'var(--warning)',
    bg: 'color-mix(in srgb, var(--warning) 14%, transparent)',
  },
  obsolete: {
    zh: '已废止',
    en: 'Obsolete',
    color: 'var(--danger)',
    bg: 'color-mix(in srgb, var(--danger) 14%, transparent)',
  },
}

function renderTypeIcon(icon: string) {
  switch (icon) {
    case 'book':
      return <Book size={14} />
    case 'file-text':
      return <FileText size={14} />
    case 'package':
      return <Package size={14} />
    case 'layout':
      return <Layout size={14} />
    case 'image':
      return <Image size={14} />
    default:
      return <Folder size={14} />
  }
}

export function LibraryView({
  selection,
  state,
  readOnly,
  language,
  onUpsertType,
  session, epoch, save, busy, expired, stale,
  onAttachFile,
  onOpenProject, onOpenKnowledge,
  onSeedSamples,
}: LibraryViewProps) {
  const zh = language === 'zh'
  const [standards, setStandards] = useState<'catalog' | { spaceId: string; item: HubLibraryItem }>()
  const [importing, setImporting] = useState(false)
  const [remove, setRemove] = useState<{ id: string; revision: number }>()
  const [draftRevision, setDraftRevision] = useState(state.revision)

  const [selectedTypeId, setSelectedTypeId] = useState<string>('all')
  const [selectedSubcategory, setSelectedSubcategory] = useState<string>('all')
  const [validityFilter, setValidityFilter] = useState<'all' | HubLibraryValidity>('all')
  const [searchQuery, setSearchQuery] = useState('')
  const [selectedItemId, setSelectedItemId] = useState<string | null>(null)

  // Inline create type
  const [addingType, setAddingType] = useState(false)
  const [newTypeName, setNewTypeName] = useState('')

  // Detail drawer draft
  const [draft, setDraft] = useState<HubLibraryItem | null>(null)
  const [tagInput, setTagInput] = useState('')
  const [projectToAdd, setProjectToAdd] = useState('')
  const [dirty, setDirty] = useState(false)
  const [saving, setSaving] = useState(false)

  // 各次编辑均创建新对象。回执只能清理发出时的那一版，不能清理后来编辑或切换后的资料。
  const currentDraft = useRef<HubLibraryItem | null>(null)
  const inFlight = useRef<HubLibraryItem | null>(null)
  const pendingCommit = useRef<HubLibraryItem | null>(null)
  // 切换详情不会取消已发送的写入。按资料 ID 保留在途版本及切走后才失败的原稿。
  const submitted = useRef(new Map<string, { item: HubLibraryItem; revision: number }>())
  useLayoutEffect(() => {
    currentDraft.current = draft
    return () => { currentDraft.current = null }
  }, [draft])
  const awaitingNextSave = saving && dirty && draft !== inFlight.current

  const pendingSelectNewRef = useRef<Set<string> | null>(null)

  const typeMap = useMemo(() => {
    const map = new Map<string, HubLibraryType>()
    for (const t of state.libraryTypes) map.set(t.id, t)
    return map
  }, [state.libraryTypes])

  const projectMap = useMemo(() => {
    const map = new Map<string, HubProject>()
    for (const p of state.projects) map.set(p.id, p)
    return map
  }, [state.projects])

  const countsByType = useMemo(() => {
    const map = new Map<string, number>()
    for (const item of state.libraryItems) {
      map.set(item.typeId, (map.get(item.typeId) ?? 0) + 1)
    }
    return map
  }, [state.libraryItems])

  const selectedItem = useMemo(
    () => state.libraryItems.find(i => i.id === selectedItemId) ?? null,
    [state.libraryItems, selectedItemId],
  )

  useEffect(() => {
    if (!pendingSelectNewRef.current) return
    const prevIds = pendingSelectNewRef.current
    const created = state.libraryItems.find(i => !prevIds.has(i.id))
    if (created) {
      pendingSelectNewRef.current = null
      setSelectedItemId(created.id)
    }
  }, [state.libraryItems])

  useEffect(() => {
    if (draft && selectedItemId === draft.id && (dirty || saving || tagInput)) return
    setRemove(undefined)
    setDraftRevision(state.revision)
    if (!selectedItem) {
      setDraft(null)
      setDirty(false)
      return
    }
    const pending = submitted.current.get(selectedItem.id)
    if (pending) {
      setDraftRevision(pending.revision)
      setDraft(pending.item)
      if (pending.item !== inFlight.current) submitted.current.delete(selectedItem.id)
    } else {
      setDraft({ ...selectedItem, tags: [...selectedItem.tags], projectIds: [...selectedItem.projectIds] })
    }
    setDirty(!!pending)
    setTagInput('')
    setProjectToAdd('')
  }, [selectedItemId, state.revision, selectedItem?.updatedAt, selectedItem?.attachedFileName, saving, dirty, tagInput])

  const activeType = selectedTypeId !== 'all' ? (typeMap.get(selectedTypeId) ?? null) : null

  const filteredItems = useMemo(() => {
    const q = searchQuery.trim().toLowerCase()
    return state.libraryItems
      .filter(item => {
        if (selectedTypeId !== 'all' && item.typeId !== selectedTypeId) return false
        if (selectedSubcategory !== 'all' && item.subcategory !== selectedSubcategory) return false
        if (validityFilter !== 'all' && item.validity !== validityFilter) return false
        if (q) {
          const typeName = typeMap.get(item.typeId)?.name ?? ''
          const haystack = [
            item.title,
            item.code,
            item.sourceOrg,
            item.region,
            item.subcategory,
            item.notes,
            item.attachedFileName ?? '',
            typeName,
            ...item.tags,
          ]
            .join(' ')
            .toLowerCase()
          if (!haystack.includes(q)) return false
        }
        return true
      })
      .sort((a, b) => b.updatedAt - a.updatedAt)
  }, [state.libraryItems, selectedTypeId, selectedSubcategory, validityFilter, searchQuery, typeMap])

  useEffect(() => {
    if (!selection) return
    setStandards(undefined)
    setImporting(false)
    setSelectedTypeId('all')
    setSelectedSubcategory('all')
    setSearchQuery('')
    setValidityFilter('all')
    setSelectedItemId(selection.id)
  }, [selection])

  const handleCreateItem = async () => {
    if (readOnly) return
    const targetType = activeType ?? state.libraryTypes[0]
    const prevIds = new Set(state.libraryItems.map(i => i.id))
    pendingSelectNewRef.current = prevIds
    try {
      const ok = await save(state.revision, guard => hubLibraryItemUpsert(session, {
        title: zh ? '未命名资料' : 'Untitled Resource',
        typeId: targetType?.id ?? 'type-other',
        subcategory:
          selectedSubcategory !== 'all'
            ? selectedSubcategory
            : (targetType?.subcategories[0] ?? ''),
        validity: 'unverified',
        storageMode: 'reference',
        tags: [],
        projectIds: [],
      }, guard))
      if (!ok) pendingSelectNewRef.current = null
    } catch {
      pendingSelectNewRef.current = null
    }
  }

  const handleCreateType = async () => {
    const name = newTypeName.trim()
    if (!name || readOnly) return
    await onUpsertType({
      name,
      icon: 'folder',
      subcategories: [zh ? '通用' : 'General'],
    })
    setNewTypeName('')
    setAddingType(false)
  }

  const commitDraft = async (nextDraft: HubLibraryItem) => {
    if (readOnly) return
    setDirty(true)
    // 排队前也要核对基准，避免恢复的旧失败稿借另一份资料的成功回执越过修订保护。
    const base = inFlight.current ? submitted.current.get(inFlight.current.id)?.revision : state.revision
    if (draftRevision !== base) { stale(); return }
    if (inFlight.current) {
      // 失焦和下拉选择可连续触发，合并到最后一次提交意图。仍在输入的草稿留到下次失焦。
      if (nextDraft !== inFlight.current) pendingCommit.current = nextDraft
      return
    }
    setSaving(true)
    let revision = draftRevision
    try {
      let candidate: HubLibraryItem | null = nextDraft
      while (candidate) {
        const sent: HubLibraryItem = candidate
        inFlight.current = sent
        submitted.current.set(sent.id, { item: sent, revision })
        pendingCommit.current = null
        let acknowledged = revision
        const saved = await save(revision, async guard => {
          const reply = await hubLibraryItemUpsert(session, {
            id: sent.id,
            title: sent.title.trim() || (zh ? '未命名资料' : 'Untitled Resource'),
            typeId: sent.typeId,
            subcategory: sent.subcategory,
            date: sent.date,
            sourceOrg: sent.sourceOrg,
            region: sent.region,
            code: sent.code,
            validity: sent.validity,
            tags: sent.tags,
            notes: sent.notes,
            storageMode: sent.storageMode,
            projectIds: sent.projectIds,
          }, guard)
          acknowledged = reply.revision
          return reply
        })
        if (saved || currentDraft.current?.id === sent.id) submitted.current.delete(sent.id)
        if (!saved || !currentDraft.current) return
        if (currentDraft.current === sent) { setDirty(false); return }
        // 同键重试可能带回其他窗口后续保存的状态，禁止把旧草稿直接建立在该修订上。
        if (acknowledged !== revision + 1) { stale(); return }
        const previous = revision
        revision = acknowledged
        setDraftRevision(base => base === previous ? acknowledged : base)
        candidate = pendingCommit.current === currentDraft.current ? pendingCommit.current : null
      }
    } finally {
      inFlight.current = null
      pendingCommit.current = null
      setSaving(false)
    }
  }

  const updateDraftField = <K extends keyof HubLibraryItem>(key: K, value: HubLibraryItem[K]) => {
    setDraft(prev => (prev ? { ...prev, [key]: value } : null))
    setDirty(true)
  }

  const handleAddTag = async () => {
    if (!draft || readOnly) return
    const tag = tagInput.trim().replace(/^#/, '')
    if (!tag || draft.tags.includes(tag)) {
      setTagInput('')
      return
    }
    const next = { ...draft, tags: [...draft.tags, tag] }
    setDraft(next)
    setTagInput('')
    await commitDraft(next)
  }

  const handleRemoveTag = async (tag: string) => {
    if (!draft || readOnly) return
    const next = { ...draft, tags: draft.tags.filter(t => t !== tag) }
    setDraft(next)
    await commitDraft(next)
  }

  const handleLinkProject = async (projectId: string) => {
    if (!draft || !projectId || readOnly) return
    if (draft.projectIds.includes(projectId)) return
    const next = { ...draft, projectIds: [...draft.projectIds, projectId] }
    setDraft(next)
    setProjectToAdd('')
    await commitDraft(next)
  }

  const handleUnlinkProject = async (projectId: string) => {
    if (!draft || readOnly) return
    const next = { ...draft, projectIds: draft.projectIds.filter(id => id !== projectId) }
    setDraft(next)
    await commitDraft(next)
  }

  const handleDeleteCurrent = async () => {
    if (!draft || readOnly || !remove || draft.id !== remove.id || busy) return
    if (remove.revision !== state.revision) { stale(); return }
    if (await save(remove.revision, guard => hubLibraryItemDelete(session, remove.id, guard))) setSelectedItemId(null)
  }

  const visibleProjectIds = draft?.projectIds.filter(id => projectMap.has(id)) ?? []
  const draftType = draft ? (typeMap.get(draft.typeId) ?? null) : null
  const unlinkedProjects = useMemo(() => {
    if (!draft) return []
    const linked = new Set(draft.projectIds)
    return state.projects.filter(p => !linked.has(p.id))
  }, [draft, state.projects])

  const standardsProps = { session, state, zh, busy, readOnly, save, stale, expired, back: () => setStandards(undefined),
    open: (id: string) => {
      const item = state.libraryItems.find(entry => entry.id === id)
      if (!item) return
      setSelectedItemId(id)
      setStandards({ spaceId: state.spaceId, item })
    } }
  if (standards === 'catalog') return <StandardsCatalog {...standardsProps} />
  if (standards && standards.spaceId === state.spaceId && standards.item.id === selectedItemId) {
    return <StandardTracking key={JSON.stringify([standards.spaceId, selectedItemId])} {...standardsProps}
      epoch={epoch} item={selectedItem ?? standards.item} removed={!selectedItem}
      openProject={onOpenProject} openKnowledge={onOpenKnowledge} />
  }

  if (importing && !readOnly) return <DirectoryImport key={epoch} session={session} state={state} save={save} busy={busy}
    stale={stale} expired={expired} zh={zh} back={id => {
      setImporting(false)
      if (id) {
        setSelectedTypeId('all')
        setSelectedSubcategory('all')
        setSearchQuery('')
        setValidityFilter('all')
        setSelectedItemId(id)
      }
    }} />
  return (
    <div data-search-dirty={dirty || saving || !!newTypeName || !!tagInput} className="hub-page hub-page--flush library-view" style={{ display: 'flex', flexDirection: 'column', height: '100%', minHeight: 0 }}>
      {/* Header */}
      <header className="hub-header">
        <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
          <h1 style={{ margin: 0, fontSize: 19, fontWeight: 650, letterSpacing: '-0.01em' }}>
            {zh ? '资料库' : 'Resource Library'}
          </h1>
          <span className="hub-badge">{state.libraryItems.length}</span>
        </div>

        <div className="library-actions">
        <button type="button" className="hub-btn hub-btn--sm" disabled={readOnly || busy || saving || dirty || !!tagInput || !!newTypeName}
          onClick={() => setStandards('catalog')}>{zh ? '导入规范目录' : 'Import standards catalog'}</button>
        <button type="button" className="hub-btn hub-btn--sm" disabled={readOnly || busy || saving || dirty || !!tagInput || !!newTypeName}
          onClick={() => setImporting(true)}><FolderOpen size={14} />{zh ? '导入目录' : 'Import folder'}</button>
        <button
          type="button"
          className="hub-btn hub-btn--primary hub-btn--sm"
          disabled={readOnly || busy || saving || dirty}
          onClick={() => void handleCreateItem()}
        >
          <Plus size={14} />
          {zh ? '新增资料' : 'Add Resource'}
        </button>
        </div>
      </header>

      {/* Main Split: Left Type Tree + Center List + Right Detail Drawer */}
      <div className={`hub-split${draft ? ' hub-split--with-drawer' : ''}`} style={{ flex: 1, minHeight: 0 }}>
        {/* Left Sidebar: Type Tree */}
        <aside className="hub-split-nav">
          <button
            type="button"
            className="hub-btn"
            onClick={() => {
              setSelectedTypeId('all')
              setSelectedSubcategory('all')
            }}
            style={{
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'space-between',
              background: selectedTypeId === 'all' ? 'var(--selected)' : 'transparent',
              color: selectedTypeId === 'all' ? 'var(--accent)' : 'var(--text)',
              borderColor: 'transparent',
              fontWeight: selectedTypeId === 'all' ? 600 : 500,
            }}
          >
            <span style={{ display: 'inline-flex', alignItems: 'center', gap: 7 }}>
              <FolderOpen size={14} />
              {zh ? '全部资料' : 'All Resources'}
            </span>
            <span className="hub-badge">{state.libraryItems.length}</span>
          </button>

          <div
            style={{
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'space-between',
              padding: '4px 6px 0',
              fontSize: 11,
              fontWeight: 600,
              color: 'var(--muted)',
            }}
          >
            <span>{zh ? '类型' : 'Types'}</span>
            {!readOnly && (
              <button
                type="button"
                title={zh ? '新建类型' : 'New type'}
                onClick={() => setAddingType(v => !v)}
                style={{
                  border: 'none',
                  background: 'transparent',
                  color: 'var(--muted)',
                  cursor: 'pointer',
                  display: 'inline-flex',
                  padding: 2,
                }}
              >
                <Plus size={13} />
              </button>
            )}
          </div>

          {addingType && !readOnly && (
            <div style={{ display: 'flex', gap: 4 }}>
              <input
                className="hub-input"
                autoFocus
                value={newTypeName}
                onChange={e => setNewTypeName(e.target.value)}
                onKeyDown={e => {
                  if (e.key === 'Enter' && !e.nativeEvent.isComposing) void handleCreateType()
                  if (e.key === 'Escape') setAddingType(false)
                }}
                placeholder={zh ? '新建类型名称…' : 'New type name…'}
                style={{ flex: 1, minWidth: 0, fontSize: 12, padding: '4px 6px' }}
              />
              <button
                type="button"
                className="hub-btn hub-btn-primary"
                onClick={() => void handleCreateType()}
                style={{ padding: '4px 8px', fontSize: 12 }}
              >
                {zh ? '加' : '+'}
              </button>
            </div>
          )}

          <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
            {state.libraryTypes.map(type => {
              const isSelected = selectedTypeId === type.id
              const count = countsByType.get(type.id) ?? 0
              return (
                <div key={type.id} style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                  <button
                    type="button"
                    className="hub-btn"
                    onClick={() => {
                      setSelectedTypeId(type.id)
                      setSelectedSubcategory('all')
                    }}
                    style={{
                      display: 'flex',
                      alignItems: 'center',
                      justifyContent: 'space-between',
                      background: isSelected ? 'var(--selected)' : 'transparent',
                      color: isSelected ? 'var(--accent)' : 'var(--text)',
                      borderColor: 'transparent',
                      fontWeight: isSelected ? 600 : 400,
                      fontSize: 13,
                    }}
                  >
                    <span style={{ display: 'inline-flex', alignItems: 'center', gap: 7, overflow: 'hidden' }}>
                      {renderTypeIcon(type.icon)}
                      <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                        {type.name}
                      </span>
                    </span>
                    <span className="hub-badge">{count}</span>
                  </button>

                  {isSelected && type.subcategories.length > 0 && (
                    <div style={{ display: 'flex', flexWrap: 'wrap', gap: 4, paddingLeft: 18, paddingBottom: 4 }}>
                      <button
                        type="button"
                        className="hub-pill"
                        onClick={() => setSelectedSubcategory('all')}
                        style={{
                          cursor: 'pointer',
                          background: selectedSubcategory === 'all' ? 'var(--accent)' : undefined,
                          color: selectedSubcategory === 'all' ? 'var(--on-accent)' : undefined,
                        }}
                      >
                        {zh ? '全部' : 'All'}
                      </button>
                      {type.subcategories.map(sub => (
                        <button
                          key={sub}
                          type="button"
                          className="hub-pill"
                          onClick={() => setSelectedSubcategory(sub)}
                          style={{
                            cursor: 'pointer',
                            background: selectedSubcategory === sub ? 'var(--accent)' : undefined,
                            color: selectedSubcategory === sub ? 'var(--on-accent)' : undefined,
                          }}
                        >
                          {sub}
                        </button>
                      ))}
                    </div>
                  )}
                </div>
              )
            })}
          </div>
        </aside>

        {/* Center Main List */}
        <div className="library-items"
          style={{
            flex: 1,
            minWidth: 0,
            flexDirection: 'column',
            overflow: 'hidden',
            background: 'var(--surface)',
          }}
        >
          {/* Search & Validity Bar */}
          <div
            style={{
              padding: '10px 16px',
              borderBottom: '1px solid var(--hub-border)',
              display: 'flex',
              alignItems: 'center',
              gap: 8,
              flexWrap: 'wrap',
              background: 'var(--surface)',
            }}
          >
            <div style={{ position: 'relative', flex: 1, minWidth: 180, display: 'flex', alignItems: 'center' }}>
              <Search
                size={14}
                style={{ position: 'absolute', left: 10, color: 'var(--muted)', pointerEvents: 'none' }}
              />
              <input
                className="hub-input"
                value={searchQuery}
                onChange={e => setSearchQuery(e.target.value)}
                placeholder={zh ? '搜索名称、编号、标签、字段…' : 'Search name, code, tags, fields…'}
                style={{ width: '100%', paddingLeft: 30 }}
              />
            </div>

            <select
              className="hub-input"
              aria-label={zh ? '按效力状态筛选' : 'Filter by validity'}
              value={validityFilter}
              onChange={e => setValidityFilter(e.target.value as 'all' | HubLibraryValidity)}
            >
              <option value="all">{zh ? '全部效力状态' : 'All validity'}</option>
              <option value="upcoming">{zh ? '待实施' : 'Upcoming'}</option>
              <option value="unverified">{zh ? '未核验' : 'Unverified'}</option>
              <option value="effective">{zh ? '现行有效' : 'Effective'}</option>
              <option value="superseded">{zh ? '已被替代' : 'Superseded'}</option>
              <option value="obsolete">{zh ? '已废止' : 'Obsolete'}</option>
            </select>
          </div>

          {/* Item Rows */}
          <div style={{ flex: 1, overflowY: 'auto', padding: 10, display: 'flex', flexDirection: 'column', gap: 6 }}>
            {state.libraryItems.length === 0 ? (
              <div
                style={{
                  padding: '52px 24px',
                  display: 'flex',
                  flexDirection: 'column',
                  alignItems: 'center',
                  gap: 10,
                  textAlign: 'center',
                }}
              >
                <FolderOpen size={38} strokeWidth={1.5} style={{ color: 'var(--muted)', opacity: 0.7 }} />
                <div style={{ fontSize: 16, fontWeight: 600 }}>{zh ? '资料库暂无资料' : 'No resources yet'}</div>
                <div style={{ fontSize: 13, color: 'var(--muted)', maxWidth: 420 }}>
                  {zh
                    ? '统一归档规范标准、合同范本、产品手册与通用模板，并可关联到多个项目；默认仅引用原件或安全复制，绝不改动原文件。'
                    : 'Archive standards, contracts, specs, and templates locally and link them across projects.'}
                </div>
                <div style={{ display: 'flex', gap: 8, marginTop: 4 }}>
                  <button
                    type="button"
                    className="hub-btn hub-btn-primary"
                    disabled={readOnly}
                    onClick={() => void handleCreateItem()}
                  >
                    {zh ? '新增资料' : 'Add Resource'}
                  </button>
                  <button
                    type="button"
                    className="hub-btn"
                    disabled={readOnly}
                    onClick={() => void onSeedSamples()}
                    style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}
                  >
                    <Sparkles size={14} />
                    {zh ? '加载入门示例' : 'Load Starter Samples'}
                  </button>
                </div>
              </div>
            ) : filteredItems.length === 0 ? (
              <div style={{ padding: 40, textAlign: 'center', color: 'var(--muted)', display: 'flex', flexDirection: 'column', alignItems: 'center', gap: 8 }}>
                <div>{zh ? '没有匹配的资料' : 'No matching resources'}</div>
                <button
                  type="button"
                  className="hub-btn"
                  onClick={() => {
                    setSearchQuery('')
                    setValidityFilter('all')
                    setSelectedTypeId('all')
                    setSelectedSubcategory('all')
                  }}
                >
                  {zh ? '清除筛选' : 'Clear filters'}
                </button>
              </div>
            ) : (
              filteredItems.map(item => {
                const type = typeMap.get(item.typeId)
                const vMeta = VALIDITY_META[item.validity]
                const isSelected = selectedItemId === item.id
                return (
                  <div
                    key={item.id}
                    role="button"
                    tabIndex={awaitingNextSave ? -1 : 0}
                    aria-pressed={isSelected}
                    onKeyDown={event => {
                      if (!awaitingNextSave && (event.key === 'Enter' || event.key === ' ')) {
                        event.preventDefault()
                        setSelectedItemId(item.id)
                      }
                    }}
                    aria-disabled={awaitingNextSave}
                    onClick={() => { if (!awaitingNextSave) setSelectedItemId(item.id) }}
                    style={{
                      padding: '10px 12px',
                      borderRadius: 8,
                      border: `1px solid ${isSelected ? 'var(--accent)' : 'var(--line)'}`,
                      background: isSelected ? 'var(--selected)' : 'var(--surface)',
                      cursor: 'pointer',
                      display: 'flex',
                      flexDirection: 'column',
                      gap: 6,
                    }}
                  >
                    <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
                      <strong style={{ fontSize: 14, flex: 1, minWidth: 140 }}>{item.title}</strong>
                      <span
                        className="hub-badge"
                        style={{ color: vMeta.color, background: vMeta.bg }}
                      >
                        {zh ? vMeta.zh : vMeta.en}
                      </span>
                      <span className="hub-pill">
                        {item.storageMode === 'managed_copy'
                          ? zh
                            ? '托管副本'
                            : 'Managed Copy'
                          : zh
                            ? '引用'
                            : 'Reference'}
                      </span>
                    </div>

                    <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap', fontSize: 12, color: 'var(--muted)' }}>
                      <span>
                        {type?.name ?? item.typeId}
                        {item.subcategory ? ` / ${item.subcategory}` : ''}
                      </span>
                      {item.code && <span>· {item.code}</span>}
                      {item.date && <span>· {item.date}</span>}
                      {item.effectiveDate && <span>· {zh ? '实施' : 'Effective'} {item.effectiveDate}</span>}
                      {item.attachedFileName && (
                        <span style={{ display: 'inline-flex', alignItems: 'center', gap: 3, color: 'var(--text)' }}>
                          <Paperclip size={11} />
                          {item.attachedFileName}
                        </span>
                      )}
                      {item.tags.map(tag => (
                        <span key={tag} className="hub-pill" style={{ fontSize: 11 }}>
                          #{tag}
                        </span>
                      ))}
                    </div>
                  </div>
                )
              })
            )}
          </div>

          {/* Bottom Hint Bar */}
          <div
            style={{
              padding: '7px 12px',
              borderTop: '1px solid var(--line)',
              background: 'var(--shell)',
              fontSize: 12,
              color: 'var(--muted)',
            }}
          >
            {zh
              ? `共 ${filteredItems.length} 份 · 支持按名称/编号/标签检索 · 选中右侧查看与编辑详情`
              : `${filteredItems.length} item${filteredItems.length === 1 ? '' : 's'} · Search by name, code, or tags · Select to view & edit details`}
          </div>
        </div>

        {/* Right-Side Detail Drawer */}
        {draft && (
          <aside
            className="hub-drawer hub-card"
            style={{
              padding: 14,
              display: 'flex',
              flexDirection: 'column',
              gap: 12,
              overflowY: 'auto',
            }}
          >
            <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between' }}>
              <strong style={{ fontSize: 15 }}>{zh ? '资料详情' : 'Resource Detail'}</strong>
              <button type="button" className="hub-btn" disabled={busy || saving || dirty || !!tagInput || !selectedItem}
                onClick={() => standardsProps.open(draft.id)}>{zh ? '效力追踪' : 'Validity tracking'}</button>
              <button
                type="button"
                className="hub-btn"
                disabled={awaitingNextSave}
                onClick={() => setSelectedItemId(null)}
                aria-label={zh ? '关闭详情' : 'Close detail'}
                style={{ padding: 4 }}
              >
                <X size={14} />
              </button>
            </div>

            {/* Editable Title */}
            <label style={{ display: 'flex', flexDirection: 'column', gap: 4, fontSize: 12 }}>
              <span style={{ color: 'var(--muted)' }}>{zh ? '资料名称' : 'Title'}</span>
              <input
                className="hub-input"
                disabled={readOnly}
                value={draft.title}
                onChange={e => updateDraftField('title', e.target.value)}
                onBlur={() => {
                  if (dirty) void commitDraft(draft)
                }}
              />
            </label>

            {selectedItem && <LibraryFiles key={JSON.stringify([session, epoch, state.revision, draft.id])}
              item={draft} session={session} spaceId={state.spaceId} revision={state.revision} readOnly={readOnly || busy}
              zh={zh} stale={stale} expired={expired} attach={() => void onAttachFile(draft.id)}
              changeMode={storageMode => {
                const next = { ...draft, storageMode }
                setDraft(next)
                void commitDraft(next)
              }} />}

            {/* Type & Subcategory */}
            <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 8 }}>
              <label style={{ display: 'flex', flexDirection: 'column', gap: 4, fontSize: 12 }}>
                <span style={{ color: 'var(--muted)' }}>{zh ? '类型' : 'Type'}</span>
                <select
                  className="hub-input"
                  disabled={readOnly}
                  value={draft.typeId}
                  onChange={e => {
                    const nextType = typeMap.get(e.target.value)
                    const next = {
                      ...draft,
                      typeId: e.target.value,
                      subcategory: nextType?.subcategories[0] ?? '',
                    }
                    setDraft(next)
                    void commitDraft(next)
                  }}
                >
                  {state.libraryTypes.map(t => (
                    <option key={t.id} value={t.id}>
                      {t.name}
                    </option>
                  ))}
                </select>
              </label>

              <label style={{ display: 'flex', flexDirection: 'column', gap: 4, fontSize: 12 }}>
                <span style={{ color: 'var(--muted)' }}>{zh ? '分类' : 'Subcategory'}</span>
                {draftType && draftType.subcategories.length > 0 ? (
                  <select
                    className="hub-input"
                    disabled={readOnly}
                    value={draft.subcategory}
                    onChange={e => {
                      const next = { ...draft, subcategory: e.target.value }
                      setDraft(next)
                      void commitDraft(next)
                    }}
                  >
                    <option value="">{zh ? '未分类' : 'None'}</option>
                    {draftType.subcategories.map(sub => (
                      <option key={sub} value={sub}>
                        {sub}
                      </option>
                    ))}
                  </select>
                ) : (
                  <input
                    className="hub-input"
                    disabled={readOnly}
                    value={draft.subcategory}
                    onChange={e => updateDraftField('subcategory', e.target.value)}
                    onBlur={() => {
                      if (dirty) void commitDraft(draft)
                    }}
                  />
                )}
              </label>
            </div>

            {/* Date & Region */}
            <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 8 }}>
              <label style={{ display: 'flex', flexDirection: 'column', gap: 4, fontSize: 12 }}>
                <span style={{ color: 'var(--muted)' }}>{zh ? '时间' : 'Date'}</span>
                <input
                  className="hub-input"
                  disabled={readOnly}
                  placeholder="YYYY-MM-DD"
                  value={draft.date}
                  onChange={e => updateDraftField('date', e.target.value)}
                  onBlur={() => {
                    if (dirty) void commitDraft(draft)
                  }}
                />
              </label>

              <label style={{ display: 'flex', flexDirection: 'column', gap: 4, fontSize: 12 }}>
                <span style={{ color: 'var(--muted)' }}>{zh ? '地区' : 'Region'}</span>
                <input
                  className="hub-input"
                  disabled={readOnly}
                  value={draft.region}
                  onChange={e => updateDraftField('region', e.target.value)}
                  onBlur={() => {
                    if (dirty) void commitDraft(draft)
                  }}
                />
              </label>
            </div>

            {/* Source Org */}
            <label style={{ display: 'flex', flexDirection: 'column', gap: 4, fontSize: 12 }}>
              <span style={{ color: 'var(--muted)' }}>{zh ? '来源单位' : 'Source Organization'}</span>
              <input
                className="hub-input"
                disabled={readOnly}
                value={draft.sourceOrg}
                onChange={e => updateDraftField('sourceOrg', e.target.value)}
                onBlur={() => {
                  if (dirty) void commitDraft(draft)
                }}
              />
            </label>

            {/* Model / Standard Code */}
            <label style={{ display: 'flex', flexDirection: 'column', gap: 4, fontSize: 12 }}>
              <span style={{ color: 'var(--muted)' }}>{zh ? '型号 / 标准编号' : 'Model / Standard Code'}</span>
              <input
                className="hub-input"
                disabled={readOnly}
                value={draft.code}
                onChange={e => updateDraftField('code', e.target.value)}
                onBlur={() => {
                  if (dirty) void commitDraft(draft)
                }}
              />
            </label>

            {/* Validity Status */}
            <label style={{ display: 'flex', flexDirection: 'column', gap: 4, fontSize: 12 }}>
              <span style={{ color: 'var(--muted)' }}>{zh ? '效力状态' : 'Validity Status'}</span>
              <select
                className="hub-input"
                disabled={readOnly || !!draft.supersededById}
                value={draft.validity}
                onChange={e => {
                  const next = { ...draft, validity: e.target.value as HubLibraryValidity }
                  setDraft(next)
                  void commitDraft(next)
                }}
              >
                <option value="upcoming">{zh ? '待实施' : 'Upcoming'}</option>
                <option value="unverified">{zh ? '未核验' : 'Unverified'}</option>
                <option value="effective">{zh ? '现行有效' : 'Effective'}</option>
                <option value="superseded">{zh ? '已被替代' : 'Superseded'}</option>
                <option value="obsolete">{zh ? '已废止' : 'Obsolete'}</option>
              </select>
              <span style={{ fontSize: 11, color: 'var(--muted)' }}>
                {zh ? '效力状态仅由人工核验确认，不从文件名自动推断。' : 'Validity is manually verified, never inferred from filename.'}
              </span>
            </label>

            {/* Tags */}
            <div style={{ display: 'flex', flexDirection: 'column', gap: 6, fontSize: 12 }}>
              <span style={{ color: 'var(--muted)' }}>{zh ? '标签' : 'Tags'}</span>
              <div style={{ display: 'flex', flexWrap: 'wrap', gap: 5 }}>
                {draft.tags.map(tag => (
                  <span key={tag} className="hub-pill" style={{ display: 'inline-flex', alignItems: 'center', gap: 4 }}>
                    #{tag}
                    {!readOnly && (
                      <button
                        type="button"
                        onClick={() => void handleRemoveTag(tag)}
                        style={{ border: 'none', background: 'transparent', color: 'inherit', cursor: 'pointer', padding: 0 }}
                      >
                        ×
                      </button>
                    )}
                  </span>
                ))}
              </div>
              {!readOnly && (
                <div style={{ display: 'flex', gap: 6 }}>
                  <input
                    className="hub-input"
                    value={tagInput}
                    onChange={e => setTagInput(e.target.value)}
                    onKeyDown={e => {
                      if (e.key === 'Enter' && !e.nativeEvent.isComposing) {
                        e.preventDefault()
                        void handleAddTag()
                      }
                    }}
                    placeholder={zh ? '添加标签后按 Enter…' : 'Add tag + Enter…'}
                    style={{ flex: 1, fontSize: 12 }}
                  />
                  <button type="button" className="hub-btn" onClick={() => void handleAddTag()} style={{ fontSize: 12 }}>
                    {zh ? '添加' : 'Add'}
                  </button>
                </div>
              )}
            </div>

            {/* Notes */}
            <label style={{ display: 'flex', flexDirection: 'column', gap: 4, fontSize: 12 }}>
              <span style={{ color: 'var(--muted)' }}>{zh ? '备注' : 'Notes'}</span>
              <textarea
                className="hub-input"
                rows={3}
                disabled={readOnly}
                value={draft.notes}
                onChange={e => updateDraftField('notes', e.target.value)}
                onBlur={() => {
                  if (dirty) void commitDraft(draft)
                }}
                style={{ resize: 'vertical' }}
              />
            </label>

            {/* Linked Projects */}
            <div
              style={{
                borderTop: '1px solid var(--line)',
                paddingTop: 10,
                display: 'flex',
                flexDirection: 'column',
                gap: 8,
              }}
            >
              <strong style={{ fontSize: 13 }}>{zh ? '用到它的项目' : 'Used in Projects'}</strong>
              <div style={{ display: 'flex', flexWrap: 'wrap', gap: 6 }}>
                {visibleProjectIds.length === 0 ? (
                  <span style={{ fontSize: 12, color: 'var(--muted)' }}>
                    {zh ? '尚未关联到任何项目' : 'Not linked to any project'}
                  </span>
                ) : (
                  visibleProjectIds.map(pid => {
                    const proj = projectMap.get(pid)
                    return (
                      <span
                        key={pid}
                        className="hub-pill"
                        style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}
                      >
                        <button
                          type="button"
                          onClick={() => onOpenProject(pid)}
                          style={{
                            border: 'none',
                            background: 'transparent',
                            color: 'var(--accent)',
                            cursor: 'pointer',
                            padding: 0,
                            fontSize: 12,
                          }}
                        >
                          {proj?.name ?? pid}
                        </button>
                        {!readOnly && (
                          <button
                            type="button"
                            onClick={() => void handleUnlinkProject(pid)}
                            style={{ border: 'none', background: 'transparent', color: 'var(--muted)', cursor: 'pointer', padding: 0 }}
                          >
                            ×
                          </button>
                        )}
                      </span>
                    )
                  })
                )}
              </div>

              {!readOnly && (
                <select
                  className="hub-input"
                  value={projectToAdd}
                  onChange={e => {
                    const pid = e.target.value
                    setProjectToAdd(pid)
                    if (pid) void handleLinkProject(pid)
                  }}
                >
                  <option value="">{zh ? '添加到项目…' : 'Add to project…'}</option>
                  {unlinkedProjects.map(p => (
                    <option key={p.id} value={p.id}>
                      {p.name}
                    </option>
                  ))}
                </select>
              )}
            </div>

            {remove && !readOnly && <div className="library-files">
              <p>{zh ? '仅移除资料库记录，不会删除来源文件或托管副本。' : 'Remove the library record only. Source files and managed copies will be kept.'}</p>
              <div className="library-actions">
                <button className="hub-btn" disabled={busy} onClick={() => setRemove(undefined)}>{zh ? '取消移除' : 'Cancel removal'}</button>
                <button className="hub-btn" disabled={busy} onClick={() => void handleDeleteCurrent()}>{zh ? '确认移除' : 'Confirm removal'}</button>
              </div>
            </div>}
            {/* Footer Actions */}
            {!readOnly && (
              <div
                style={{
                  borderTop: '1px solid var(--line)',
                  paddingTop: 10,
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  gap: 8,
                }}
              >
                <button
                  type="button"
                  className="hub-btn"
                  disabled={busy || dirty || !!remove}
                  onClick={() => setRemove({ id: draft.id, revision: draftRevision })}
                  style={{
                    color: 'var(--danger)',
                    display: 'inline-flex',
                    alignItems: 'center',
                    gap: 5,
                  }}
                >
                  <Trash2 size={13} />
                  {zh ? '移除记录' : 'Remove record'}
                </button>
                <button
                  type="button"
                  className="hub-btn hub-btn-primary"
                  disabled={!dirty || saving}
                  onClick={() => void commitDraft(draft)}
                >
                  {saving ? (zh ? '保存中…' : 'Saving…') : zh ? '保存修改' : 'Save'}
                </button>
              </div>
            )}
          </aside>
        )}
      </div>
    </div>
  )
}

export default LibraryView
