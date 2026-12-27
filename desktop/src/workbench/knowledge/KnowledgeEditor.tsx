import { useLayoutEffect, useMemo, useRef, useState, type MutableRefObject } from 'react'
import { PanelLeftOpen, Star, Maximize2, Minimize2, Download, Trash2 } from 'lucide-react'
import type { HubKnowledgePage, KnowledgeReference } from '../../bridge/hub'
import type { KnowledgeViewProps } from '../KnowledgeView'
import { BlockEditor } from './BlockEditor'
import { COVER_PRESETS, ICON_CHOICES, downloadTextFile, formatTimestamp, parseOutline } from './Markdown'
import { useKnowledgeDraft } from './useKnowledgeDraft'
import { toMarkdown, candidates } from './blocks'
import { KnowledgeHistory } from './KnowledgeHistory'
import './knowledge.css'

export type EditorProps = Pick<
  KnowledgeViewProps,
  | 'state'
  | 'session'
  | 'onUpsertPage'
  | 'onRestoreVersion'
  | 'readOnly'
  | 'openReference'
  | 'onTrashPage'
  | 'suspended'
> & {
  page: HubKnowledgePage
  zh: boolean
  focusMode: boolean
  sidebarOpen: boolean
  setSidebarOpen: (show: boolean) => void
  setFocusMode: (show: boolean) => void
  leave: MutableRefObject<() => Promise<boolean>>
  navigation: MutableRefObject<number>
  created: MutableRefObject<(revision: number) => void>
  openPage: (id: string) => void
  createChild: () => Promise<void>
}

export function KnowledgeEditor(props: EditorProps) {
  const { page, zh, state, focusMode, setFocusMode, sidebarOpen, setSidebarOpen, readOnly, openPage } = props
  const draft = useKnowledgeDraft(props)
  const { reading, setReading } = draft
  const { input, edit, dirty, saving, failed, save, stale } = draft
  const [preview, setPreview] = useState(false)
  const [history, setHistory] = useState(false)
  const [version, setVersion] = useState<string>()
  const [customize, setCustomize] = useState(false)
  const [review, setReview] = useState<string>()
  const editor = useRef<HTMLDivElement>(null)
  const cover = COVER_PRESETS.find((c) => c.id === input.cover)
  const locked = readOnly || !!draft.discarding || reading || stale || saving || !!props.suspended
  const canSave = !locked && !!input.title?.trim()
  const backlinks = state.knowledgePages.filter((p) => p.trashedAt === null && page.backlinkIds?.includes(p.id))
  const parent = state.knowledgePages.find((p) => p.id === page.parentId && p.trashedAt === null)
  const markdown = useMemo(() => {
    const labels = new Map<string, string>()
    for (const kind of new Set(input.references?.map((r) => r.kind))) {
      const index = new Map(candidates(state, kind).map((c) => [c.id, c.name]))
      for (const r of input.references ?? []) {
        if (r.kind !== kind) continue
        const title = index.get(r.targetId) ?? (zh ? '引用失联' : 'Missing reference')
        labels.set(r.blockId, [labels.get(r.blockId), '[[' + title + ']]'].filter(Boolean).join(' '))
      }
    }
    return toMarkdown(input, labels)
  }, [input, state, zh])
  const outline = input.blocks
    ? input.blocks.filter((b) => b.type === 'heading').map((b) => ({ id: b.id, text: b.text, lineIndex: 0 }))
    : parseOutline(markdown)
  const [jump, setJump] = useState<{ ref: KnowledgeReference; revision: number }>()
  const follow = async (r: KnowledgeReference) => {
    if (r.kind === 'page') openPage(r.targetId)
    else {
      const key = ++props.navigation.current
      if (!(await props.leave.current()) || key !== props.navigation.current || !editor.current) return
      const revision = dirty || saving ? draft.acceptedRevision.current : state.revision
      if (revision !== undefined) setJump({ ref: r, revision })
    }
  }
  // 等回执落入当前工作台，再用新修订打开精确 ID。后续修订或目标失联直接取消。
  useLayoutEffect(() => {
    if (!jump) return
    setJump(undefined)
    const { ref, revision } = jump
    if (ref.kind === 'page' || revision !== state.revision || dirty || reading || props.suspended) return
    if (
      !page.references?.some(
        (r) =>
          r.blockId === ref.blockId && r.targetId === ref.targetId && r.kind === ref.kind && r.available !== false,
      )
    )
      return
    if (candidates(state, ref.kind).some((c) => c.id === ref.targetId)) props.openReference(ref.kind, ref.targetId)
  }, [jump, dirty, state, page, reading, props.suspended, props.openReference])
  const go = (id: string, line: number) => {
    const root = editor.current
    if (!root) return
    const node = input.blocks
      ? document.getElementById('kb-' + id)
      : root.querySelector('[data-heading-id="' + id + '"]')
    if (node) node.scrollIntoView({ block: 'center' })
    else {
      const el = root.querySelector('textarea')
      el?.focus()
      const pos = markdown.split('\n').slice(0, line).join('\n').length + (line ? 1 : 0)
      el?.setSelectionRange(pos, pos)
    }
  }
  const cleanupWarning = zh
    ? '本机草稿未能清除，之后可能再次出现。'
    : 'The local draft could not be removed and may appear again.'
  const discard = () => {
    if (confirm(zh ? '放弃本次编辑？' : 'Discard these edits?')) draft.discard()
  }
  const toggleFocus = zh ? (focusMode ? '退出沉浸' : '沉浸写作') : focusMode ? 'Exit focus' : 'Focus mode'
  return (
    <div
      ref={editor}
      inert={draft.frozen}
      className="kb-editor"
      data-search-dirty={dirty || saving || !!version || reading}
      data-knowledge-reading={reading || undefined}
      data-knowledge-clearing={draft.discarding}
      onCompositionStart={() => {
        props.navigation.current++
        draft.setComposing(true)
      }}
      onCompositionEnd={() => draft.setComposing(false)}
      onBlur={(e) => {
        if (!failed && !e.currentTarget.contains(e.relatedTarget as Node | null)) void save()
      }}
      onKeyDown={(e) => {
        if (e.nativeEvent.isComposing) return
        if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 's') {
          e.preventDefault()
          if (canSave) void save()
        }
      }}
    >
      <div className="kb-toolbar kb-row" inert={!!draft.discarding}>
        {!sidebarOpen && !focusMode && (
          <button
            className="hub-btn"
            aria-label={zh ? '展开侧栏' : 'Show sidebar'}
            onClick={() => setSidebarOpen(true)}
          >
            <PanelLeftOpen size={15} />
          </button>
        )}
        {parent && (
          <button className="hub-btn kb-parent" title={parent.title} onClick={() => openPage(parent.id)}>
            {parent.title}
          </button>
        )}
        <button
          className="hub-btn"
          disabled={readOnly}
          aria-label={zh ? '收藏' : 'Favorite'}
          aria-pressed={input.favorite}
          onClick={() => edit({ favorite: !input.favorite })}
        >
          <Star size={15} fill={input.favorite ? 'currentColor' : 'none'} />
        </button>
        <button className="hub-btn" aria-pressed={preview} disabled={reading} onClick={() => setPreview(!preview)}>
          {preview ? (zh ? '编辑' : 'Edit') : zh ? '预览' : 'Preview'}
        </button>
        {!readOnly && (
          <>
            <button className="hub-btn hub-btn-primary" disabled={!canSave || !dirty} onClick={() => void save()}>
              {zh ? '保存' : 'Save'}
            </button>
            <button
              className="hub-btn"
              disabled={locked}
              onClick={() => setVersion(version === undefined ? '' : undefined)}
            >
              {zh ? '保存版本' : 'Save version'}
            </button>
          </>
        )}
        <button className="hub-btn" aria-expanded={history} disabled={reading} onClick={() => setHistory(!history)}>
          {zh ? '版本历史' : 'Version history'} ({page.versions.length})
        </button>
        <button
          className="hub-btn"
          title={toggleFocus}
          aria-label={toggleFocus}
          onClick={() => setFocusMode(!focusMode)}
        >
          {focusMode ? <Minimize2 size={15} /> : <Maximize2 size={15} />}
        </button>
        <button
          className="hub-btn"
          title={zh ? '导出 Markdown' : 'Export Markdown'}
          aria-label={zh ? '导出 Markdown' : 'Export Markdown'}
          onClick={() => {
            if (
              input.blocks?.length &&
              !confirm(
                zh
                  ? '导出 Markdown 文本，附件与引用仅保留名称，不包含历史版本。'
                  : 'Export Markdown text? Only attachment and reference names are retained. History is omitted.',
              )
            )
              return
            downloadTextFile((input.title ?? page.title).replace(/[\\/:*?"<>|]/g, '_') + '.md', markdown)
          }}
        >
          <Download size={15} />
        </button>
        <button
          className="hub-btn"
          aria-label={zh ? '移入回收站' : 'Move to trash'}
          disabled={locked || dirty}
          onClick={() => void props.onTrashPage(page.id, false)}
        >
          <Trash2 size={15} />
        </button>
        <small role="status">
          {draft.uncleared
            ? zh
              ? '已放弃本窗口输入'
              : 'Window edits discarded'
            : saving
              ? zh
                ? '保存中…'
                : 'Saving…'
              : dirty
                ? zh
                  ? '未保存'
                  : 'Unsaved'
                : zh
                  ? '已保存'
                  : 'Saved'}
        </small>
      </div>
      {draft.discarding && (
        <div role="alert" className="kb-row">
          {draft.discarding === 'pending' ? (
            zh ? (
              '正在清理草稿…'
            ) : (
              'Removing draft…'
            )
          ) : (
            <>
              {zh
                ? '未能清理本机草稿，已保留你的输入。'
                : 'Could not remove the local draft. Your edits are still here.'}
              <button className="hub-btn" onClick={draft.discard}>
                {zh ? '重试清理' : 'Retry cleanup'}
              </button>
              <button className="hub-btn" onClick={draft.continueEditing}>
                {zh ? '继续编辑' : 'Resume editing'}
              </button>
              <button
                className="hub-btn"
                onClick={() => {
                  if (
                    confirm(
                      cleanupWarning +
                        (zh
                          ? '仅放弃本窗口输入？未暂存的修改将丢失。'
                          : ' Discard edits in this window only? Unsaved changes will be lost.'),
                    )
                  )
                    draft.abandonWindowInput()
                }}
              >
                {zh ? '仅放弃本窗口输入' : 'Discard edits in this window only'}
              </button>
            </>
          )}
        </div>
      )}
      <div inert={!!draft.discarding} className="kb-scroll" key={history ? 'history' : 'editor'}>
        {draft.uncleared && <p role="alert">{cleanupWarning}</p>}
        {!draft.discarding && (failed || stale || (dirty && (draft.backupError || !input.title?.trim()))) && (
          <div role="alert" className="kb-row">
            {stale
              ? zh
                ? '工作台已变化，已保留你的输入。请核对最新页面。'
                : 'Workspace changed. Your edits are kept. Compare with the current page.'
              : zh
                ? '草稿尚未写入页面，请核对后保存。'
                : 'Draft not published. Review before saving.'}
            {dirty && (
              <button className="hub-btn" disabled={saving || reading} onClick={discard}>
                {zh ? '放弃编辑' : 'Discard edits'}
              </button>
            )}
            {(stale || draft.reviewNeeded) && (
              <details>
                <summary>{zh ? '当前页面' : 'Current page'}</summary>
                <pre>{toMarkdown(page)}</pre>
              </details>
            )}
          </div>
        )}
        {draft.backupError && (
          <p role="alert">
            {zh ? '本机草稿读写失败，请手动保存页面。' : 'Local drafts unavailable. Save the page manually.'}
          </p>
        )}
        {!input.title?.trim() && <p role="alert">{zh ? '请输入页面标题' : 'Enter a page title'}</p>}
        {draft.drafts.map((d) => (
          <div key={d.draftId} className="kb-recovery">
            <div className="kb-row">
              <strong>{zh ? '本机草稿' : 'Local draft'}</strong> {formatTimestamp(d.updatedAt)}
              <button className="hub-btn" onClick={() => setReview(review === d.draftId ? undefined : d.draftId)}>
                {zh ? '查看草稿' : 'Review draft'}
              </button>
              <button
                className="hub-btn"
                disabled={locked}
                onClick={() => {
                  if (confirm(zh ? '删除这份本机草稿？' : 'Delete this local draft?')) draft.clear(d)
                }}
              >
                {zh ? '删除草稿' : 'Delete draft'}
              </button>
            </div>
            {review === d.draftId && (
              <>
                {d.baseRevision !== state.revision && (
                  <p>
                    {zh
                      ? '此草稿来自较早的工作台版本。恢复后请对照当前页面。'
                      : 'This draft uses an older revision. Compare it before saving.'}
                  </p>
                )}
                <strong>{d.input.title}</strong>
                <pre>{toMarkdown(d.input)}</pre>
                <button
                  className="hub-btn"
                  disabled={locked || dirty}
                  onClick={() => {
                    draft.recover(d)
                    setReview(undefined)
                    setHistory(false)
                  }}
                >
                  {zh ? '恢复到编辑器' : 'Load into editor'}
                </button>
              </>
            )}
          </div>
        ))}
        {version !== undefined && (
          <form
            className="kb-row"
            onSubmit={async (e) => {
              e.preventDefault()
              if (canSave && version.trim() && (await save(version.trim()))) setVersion(undefined)
            }}
          >
            <input
              className="hub-input"
              autoFocus
              maxLength={160}
              aria-label={zh ? '版本名称' : 'Version name'}
              placeholder={zh ? '版本名称' : 'Version name'}
              value={version}
              onChange={(e) => {
                props.navigation.current++
                setVersion(e.target.value)
              }}
            />
            <button className="hub-btn" disabled={!version.trim() || !canSave}>
              {zh ? '确认保存版本' : 'Confirm version'}
            </button>
            <button className="hub-btn" type="button" onClick={() => setVersion(undefined)}>
              {zh ? '取消' : 'Cancel'}
            </button>
          </form>
        )}
        {history ? (
          <KnowledgeHistory {...props} locked={locked || dirty} close={() => setHistory(false)} />
        ) : (
          <>
            <div className="kb-title kb-row" style={{ background: cover?.bg }}>
              <button
                className="hub-btn"
                aria-label={zh ? '图标与封面' : 'Icon and cover'}
                disabled={readOnly}
                onClick={() => setCustomize(!customize)}
              >
                {input.icon === 'file-text' ? '📄' : input.icon || '📄'}
              </button>
              <input
                className="hub-input"
                aria-label={zh ? '页面标题' : 'Page title'}
                placeholder={zh ? '页面标题' : 'Page title'}
                readOnly={readOnly}
                maxLength={512}
                value={input.title ?? ''}
                onChange={(e) => edit({ title: e.target.value })}
              />
            </div>
            {customize && (
              <div className="kb-row">
                {ICON_CHOICES.map((icon) => (
                  <button key={icon} onClick={() => edit({ icon })}>
                    {icon}
                  </button>
                ))}
                {COVER_PRESETS.map((c) => (
                  <button key={c.id} className="hub-btn" onClick={() => edit({ cover: c.id })}>
                    {zh ? c.label : c.id}
                  </button>
                ))}
                <button className="hub-btn" onClick={() => edit({ cover: null })}>
                  {zh ? '移除封面' : 'Remove cover'}
                </button>
              </div>
            )}
            <div className="kb-row kb-context">
              {!readOnly && (
                <button className="hub-btn" disabled={locked} onClick={() => void props.createChild()}>
                  {zh ? '新建子页面' : 'New subpage'}
                </button>
              )}
              {backlinks.length > 0 && (
                <small>
                  {zh ? '反向链接' : 'Backlinks'} ({backlinks.length})
                </small>
              )}
              {backlinks.map((p) => (
                <button className="hub-btn" key={p.id} title={p.title} onClick={() => openPage(p.id)}>
                  {p.title} · {p.id.slice(-6)}
                </button>
              ))}
            </div>
            {!!outline.length && (
              <details>
                <summary>{zh ? '大纲' : 'Outline'}</summary>
                {outline.map((h) => (
                  <button key={h.id} className="hub-btn" onClick={() => go(h.id, h.lineIndex)}>
                    {h.text}
                  </button>
                ))}
              </details>
            )}
            <BlockEditor
              {...props}
              onReading={(active) => {
                if (active) props.navigation.current++
                setReading(active)
              }}
              input={input}
              edit={edit}
              follow={follow}
              preview={preview}
            />
          </>
        )}
      </div>
    </div>
  )
}
