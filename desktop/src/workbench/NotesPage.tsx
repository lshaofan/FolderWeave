import { useEffect, useMemo, useRef, useState } from 'react'
import { CheckCircle2, ListTodo, Pin, Plus, Search, StickyNote, Trash2 } from 'lucide-react'
import type { HubNoteColor, HubNoteInput, HubStickyNote } from '../bridge/hub'

const NOTE_COLORS: readonly { id: HubNoteColor; labelZh: string; labelEn: string }[] = [
  { id: 'yellow', labelZh: '暖黄纸', labelEn: 'Yellow' },
  { id: 'blue', labelZh: '浅蓝纸', labelEn: 'Blue' },
  { id: 'mint', labelZh: '薄荷纸', labelEn: 'Mint' },
  { id: 'pink', labelZh: '樱粉纸', labelEn: 'Pink' },
]

export function formatRelativeTime(timestamp: number, language: 'zh' | 'en'): string {
  if (!timestamp || timestamp <= 0) {
    return language === 'zh' ? '刚刚' : 'Just now'
  }
  const ms = timestamp < 1e12 ? timestamp * 1000 : timestamp
  const diffSec = Math.max(0, Math.floor((Date.now() - ms) / 1000))
  if (diffSec < 60) {
    return language === 'zh' ? '刚刚' : 'Just now'
  }
  const diffMin = Math.floor(diffSec / 60)
  if (diffMin < 60) {
    return language === 'zh' ? `${diffMin} 分钟前` : `${diffMin}m ago`
  }
  const diffHour = Math.floor(diffMin / 60)
  if (diffHour < 24) {
    return language === 'zh' ? `${diffHour} 小时前` : `${diffHour}h ago`
  }
  const diffDay = Math.floor(diffHour / 24)
  if (diffDay < 7) {
    return language === 'zh' ? `${diffDay} 天前` : `${diffDay}d ago`
  }
  const d = new Date(ms)
  const mm = String(d.getMonth() + 1).padStart(2, '0')
  const dd = String(d.getDate()).padStart(2, '0')
  return `${mm}/${dd}`
}

export type StickyNoteCardProps = {
  note: HubStickyNote
  readOnly: boolean
  language: 'zh' | 'en'
  autoFocus?: boolean
  onUpsertNote: (input: HubNoteInput) => Promise<void>
  onDeleteNote: (noteId: string) => Promise<void>
  onNoteToTodo: (noteId: string) => Promise<void>
}

export function StickyNoteCard({
  note,
  readOnly,
  language,
  autoFocus = false,
  onUpsertNote,
  onDeleteNote,
  onNoteToTodo,
}: StickyNoteCardProps) {
  const isZh = language === 'zh'
  const [draft, setDraft] = useState(note.content)
  const [converting, setConverting] = useState(false)
  const focusedRef = useRef(false)
  const dirtyRef = useRef(false)
  const timerRef = useRef<number | null>(null)
  const textareaRef = useRef<HTMLTextAreaElement | null>(null)

  useEffect(() => {
    if (!focusedRef.current) {
      setDraft(note.content)
      dirtyRef.current = false
    }
  }, [note.id, note.content, note.updatedAt])

  useEffect(() => {
    if (autoFocus && !readOnly) {
      textareaRef.current?.focus()
    }
  }, [autoFocus, readOnly])

  useEffect(() => {
    return () => {
      if (timerRef.current !== null) {
        window.clearTimeout(timerRef.current)
      }
    }
  }, [])

  const flushSave = async (nextContent: string) => {
    if (readOnly) return
    if (timerRef.current !== null) {
      window.clearTimeout(timerRef.current)
      timerRef.current = null
    }
    if (!dirtyRef.current && nextContent === note.content) return
    dirtyRef.current = false
    await onUpsertNote({ id: note.id, content: nextContent })
  }

  const handleChange = (value: string) => {
    setDraft(value)
    dirtyRef.current = value !== note.content
    if (readOnly) return
    if (timerRef.current !== null) {
      window.clearTimeout(timerRef.current)
    }
    timerRef.current = window.setTimeout(() => {
      timerRef.current = null
      if (dirtyRef.current) {
        dirtyRef.current = false
        void onUpsertNote({ id: note.id, content: value })
      }
    }, 600)
  }

  const handleConvertToTodo = async () => {
    if (readOnly || converting || !draft.trim()) return
    setConverting(true)
    try {
      if (dirtyRef.current || draft !== note.content) {
        await flushSave(draft)
      }
      await onNoteToTodo(note.id)
    } finally {
      setConverting(false)
    }
  }

  return (
    <article
      className="hub-sticky-note"
      data-color={note.color}
      data-pinned={note.pinned ? 'true' : 'false'}
    >
      <textarea
        ref={textareaRef}
        className="hub-sticky-textarea"
        value={draft}
        readOnly={readOnly}
        placeholder={isZh ? '随手记点什么…' : 'Write a quick note…'}
        aria-label={isZh ? '便签内容' : 'Sticky note content'}
        onFocus={() => {
          focusedRef.current = true
        }}
        onBlur={() => {
          focusedRef.current = false
          void flushSave(draft)
        }}
        onChange={e => handleChange(e.target.value)}
      />

      <footer className="hub-sticky-footer">
        <span className="hub-sticky-time">{formatRelativeTime(note.updatedAt, language)}</span>
        <div className="hub-sticky-actions">
          {note.convertedTodoId ? (
            <span className="hub-sticky-converted" title={isZh ? '已转为待办' : 'Converted to todo'}>
              <CheckCircle2 size={11} />
              {isZh ? '已转待办' : 'In Todos'}
            </span>
          ) : (
            <button
              type="button"
              className="hub-sticky-action-btn"
              disabled={readOnly || converting || !draft.trim()}
              title={isZh ? '转成待办' : 'Convert to todo'}
              onClick={() => void handleConvertToTodo()}
            >
              <ListTodo />
              <span>{isZh ? '转成待办' : 'To Todo'}</span>
            </button>
          )}

          <button
            type="button"
            className={`hub-sticky-action-btn${note.pinned ? ' hub-sticky-action-btn--pinned' : ''}`}
            disabled={readOnly}
            aria-pressed={note.pinned}
            title={note.pinned ? (isZh ? '取消置顶' : 'Unpin') : (isZh ? '置顶' : 'Pin')}
            onClick={() => void onUpsertNote({ id: note.id, pinned: !note.pinned })}
          >
            <Pin />
          </button>

          <div className="hub-sticky-colors" role="group" aria-label={isZh ? '便签纸色' : 'Paper color'}>
            {NOTE_COLORS.map(swatch => (
              <button
                key={swatch.id}
                type="button"
                className="hub-sticky-color-dot"
                data-swatch={swatch.id}
                disabled={readOnly}
                aria-pressed={note.color === swatch.id}
                aria-label={isZh ? swatch.labelZh : swatch.labelEn}
                title={isZh ? swatch.labelZh : swatch.labelEn}
                onClick={() => void onUpsertNote({ id: note.id, color: swatch.id })}
              />
            ))}
          </div>

          <button
            type="button"
            className="hub-sticky-action-btn"
            disabled={readOnly}
            aria-label={isZh ? '删除便签' : 'Delete note'}
            title={isZh ? '删除' : 'Delete'}
            onClick={() => void onDeleteNote(note.id)}
          >
            <Trash2 />
          </button>
        </div>
      </footer>
    </article>
  )
}

export type NotesPageProps = {
  notes: HubStickyNote[]
  readOnly: boolean
  language: 'zh' | 'en'
  onUpsertNote: (input: HubNoteInput) => Promise<void>
  onDeleteNote: (noteId: string) => Promise<void>
  onNoteToTodo: (noteId: string) => Promise<void>
}

export function NotesPage({
  notes,
  readOnly,
  language,
  onUpsertNote,
  onDeleteNote,
  onNoteToTodo,
}: NotesPageProps) {
  const isZh = language === 'zh'
  const [query, setQuery] = useState('')
  const [creating, setCreating] = useState(false)

  const sortedFiltered = useMemo(() => {
    const q = query.trim().toLowerCase()
    const filtered = q
      ? notes.filter(note => note.content.toLowerCase().includes(q))
      : notes
    return filtered.slice().sort((a, b) => {
      if (a.pinned !== b.pinned) return a.pinned ? -1 : 1
      return b.updatedAt - a.updatedAt
    })
  }, [notes, query])

  const handleCreate = async () => {
    if (readOnly || creating) return
    setCreating(true)
    try {
      await onUpsertNote({ content: '', color: 'yellow' })
    } finally {
      setCreating(false)
    }
  }

  return (
    <section className="hub-page" aria-label={isZh ? '随手记' : 'Sticky Notes'}>
      <header className="hub-topbar">
        <div className="hub-topbar-left">
          <div className="hub-topbar-title-row">
            <h1 className="hub-title">{isZh ? '随手记' : 'Sticky Notes'}</h1>
            <span className="hub-badge">{notes.length}</span>
          </div>
          <p className="hub-subtitle">
            {isZh
              ? '临时灵感、会议要点与片段备忘，一键可转为待办'
              : 'Capture fleeting ideas and meeting snippets, convert to todos in one click'}
          </p>
        </div>

        <div className="hub-topbar-actions">
          <div className="hub-search-wrap">
            <Search />
            <input
              type="search"
              className="hub-input"
              value={query}
              onChange={e => setQuery(e.target.value)}
              placeholder={isZh ? '搜索便签' : 'Search notes'}
              aria-label={isZh ? '搜索便签' : 'Search notes'}
            />
          </div>
          <button
            type="button"
            className="hub-btn hub-btn--primary"
            disabled={readOnly || creating}
            onClick={() => void handleCreate()}
          >
            <Plus />
            <span>{isZh ? '新便签' : 'New Note'}</span>
          </button>
        </div>
      </header>

      {sortedFiltered.length === 0 ? (
        <div className="hub-card">
          <div className="hub-empty">
            <StickyNote />
            <div>
              {query.trim()
                ? (isZh ? '没有匹配的便签' : 'No matching notes')
                : (isZh ? '还没有便签，记下第一条想法吧' : 'No sticky notes yet')}
            </div>
            {!query.trim() && (
              <button
                type="button"
                className="hub-btn hub-btn--primary hub-btn--sm"
                disabled={readOnly || creating}
                onClick={() => void handleCreate()}
              >
                <Plus />
                <span>{isZh ? '新便签' : 'New Note'}</span>
              </button>
            )}
          </div>
        </div>
      ) : (
        <div className="hub-notes-grid">
          {sortedFiltered.map((note, idx) => (
            <StickyNoteCard
              key={note.id}
              note={note}
              readOnly={readOnly}
              language={language}
              autoFocus={idx === 0 && note.content === ''}
              onUpsertNote={onUpsertNote}
              onDeleteNote={onDeleteNote}
              onNoteToTodo={onNoteToTodo}
            />
          ))}
        </div>
      )}
    </section>
  )
}

export default NotesPage
