import { useEffect, useMemo, useRef, useState, type DragEvent, type KeyboardEvent } from 'react'
import { ArrowDown, ArrowUp, GripVertical, Plus, X } from 'lucide-react'
import type { HubKnowledgeInput, KnowledgeBlock, KnowledgeReference } from '../../bridge/hub'
import { captureTransfer } from '../../graph/transfer'
import { block, candidates, names } from './blocks'
import { Attachment, prepareFile, allowedMedia, type Media } from './Attachment'
import type { EditorProps } from './KnowledgeEditor'
import { allBlocks } from './useKnowledgeDraft'
import { Markdown, CodePreview } from './Markdown'

type Kind = KnowledgeReference['kind']
type Choice = keyof typeof names
type Props = Pick<EditorProps, 'state' | 'zh' | 'session' | 'readOnly' | 'page'> & {
  input: HubKnowledgeInput
  edit: (next: HubKnowledgeInput) => void
  follow: (ref: KnowledgeReference) => void
  preview: boolean
  versionId?: string
  onReading?: (reading: boolean) => void
}
type Menu = { after: string; slash?: number; kind?: Kind; marker?: string }
const slash = /(?:^|\n)\/$/
function replace(
  blocks: KnowledgeBlock[],
  id: string,
  transform: (b: KnowledgeBlock) => KnowledgeBlock[],
): KnowledgeBlock[] {
  return blocks.flatMap((b) =>
    b.id === id ? transform(b) : b.children ? [{ ...b, children: replace(b.children, id, transform) }] : [b],
  )
}
function Table({
  rows,
  set,
  zh,
  readOnly,
}: {
  rows: string[][]
  set: (rows: string[][]) => void
  zh: boolean
  readOnly: boolean
}) {
  const count = rows[0]?.length ?? 0
  return (
    <div className="kb-table">
      <table>
        <tbody>
          {rows.map((row, i) => (
            <tr key={i}>
              {row.map((cell, j) => (
                <td key={j}>
                  <input
                    aria-label={zh ? `第 ${i + 1} 行第 ${j + 1} 列` : `Row ${i + 1} column ${j + 1}`}
                    readOnly={readOnly}
                    value={cell}
                    onChange={(e) =>
                      set(rows.map((r, a) => (a !== i ? r : r.map((v, c) => (c === j ? e.target.value : v)))))
                    }
                  />
                </td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
      {!readOnly && (
        <div className="kb-row">
          <button disabled={rows.length >= 500} onClick={() => set([...rows, Array(count).fill('')])}>
            {zh ? '加行' : 'Add row'}
          </button>
          <button disabled={count >= 100} onClick={() => set(rows.map((row) => [...row, '']))}>
            {zh ? '加列' : 'Add column'}
          </button>
          <button disabled={rows.length < 2} onClick={() => set(rows.slice(0, -1))}>
            {zh ? '删除末行' : 'Remove last row'}
          </button>
          <button disabled={count < 2} onClick={() => set(rows.map((row) => row.slice(0, -1)))}>
            {zh ? '删除末列' : 'Remove last column'}
          </button>
        </div>
      )}
    </div>
  )
}

export function BlockEditor({
  input,
  state,
  page,
  zh,
  session,
  readOnly,
  preview,
  edit,
  follow,
  versionId,
  onReading,
}: Props) {
  const [menu, setMenu] = useState<Menu>()
  const menuList = useRef<HTMLDivElement>(null)
  useEffect(() => {
    if (menu) menuList.current?.scrollIntoView?.({ block: 'nearest' })
  }, [menu])
  const [query, setQuery] = useState('')
  const [fileError, setFileError] = useState(false)
  const [busy, setBusy] = useState(false)
  const queue = useRef<{ files: File[]; kind: Media; point?: Menu }[]>([])
  const processing = useRef<symbol | undefined>(undefined)
  const currentInsert = useRef<typeof insert | undefined>(undefined)
  const requested = useRef<Media>('attachment')
  const picker = useRef<HTMLInputElement>(null)
  const composing = useRef(false)
  const dragging = useRef('')
  const live = useRef(true)
  const latest = useRef(input)
  latest.current = input
  const locked = readOnly || preview
  const [folds, setFolds] = useState(new Map<string, boolean>())
  useEffect(() => {
    setFolds(new Map())
  }, [locked, versionId])
  const choices = useMemo(
    () => (menu?.kind ? candidates(state, menu.kind).filter((c) => menu.kind !== 'page' || c.id !== page.id) : []),
    [state, menu?.kind, page.id],
  )
  const refs = input.references ?? []
  const labels = useMemo(() => {
    const labels = new Map<string, string>()
    for (const kind of new Set(refs.map((r) => r.kind))) {
      const index = new Map(candidates(state, kind).map((c) => [c.id, c.name]))
      for (const ref of refs) {
        const name = index.get(ref.targetId)
        if (ref.kind === kind && name && ref.available !== false)
          labels.set(JSON.stringify([ref.blockId, kind, ref.targetId]), name)
      }
    }
    return labels
  }, [refs, state])
  useEffect(() => {
    live.current = true
    return () => {
      live.current = false
      processing.current = undefined
      queue.current = []
    }
  }, [])
  const blocks = input.blocks ?? []
  const open = (after = '', at?: number) => {
    setQuery('')
    setMenu({ after, slash: at })
  }
  const menuKeys = (e: KeyboardEvent) => {
    if (!menu || e.nativeEvent.isComposing) return
    if (e.key === 'Escape') {
      e.stopPropagation()
      e.preventDefault()
      setMenu(undefined)
    }
    if (['ArrowDown', 'ArrowUp', 'Enter'].includes(e.key)) {
      const items = Array.from(
        e.currentTarget.closest('.kb-area')?.querySelectorAll<HTMLElement>('[role="option"]') ?? [],
      )
      if (!items.length) return
      e.preventDefault()
      const index = items.indexOf(e.target as HTMLElement)
      if (e.key === 'Enter') items[Math.max(index, 0)]?.click()
      else items[(index + (e.key === 'ArrowDown' ? 1 : -1) + items.length) % items.length]?.focus()
    }
  }
  const insert = (add: KnowledgeBlock[], extra: HubKnowledgeInput = {}, point = menu) => {
    const latestInput = latest.current
    const text = latestInput.content ?? ''
    const clean = (t: string) =>
      point?.slash !== t.length
        ? t
        : point.marker && t.endsWith(point.marker)
          ? t.slice(0, -point.marker.length)
          : slash.test(t)
            ? t.replace(slash, '')
            : t
    let next = latestInput.blocks ?? []
    if (point?.after && allBlocks(next).some((b) => b.id === point.after)) {
      next = replace(next, point.after, (b) => [{ ...b, text: clean(b.text) }, ...add])
    } else next = [...(next.length ? next : clean(text) ? [block('paragraph', clean(text))] : []), ...add]
    const patch = { content: undefined, blocks: next, ...extra }
    latest.current = { ...latestInput, ...patch }
    edit(patch)
    setMenu(undefined)
    requestAnimationFrame(() => {
      if (live.current)
        document
          .getElementById('kb-' + add[0]?.id)
          ?.querySelector<HTMLElement>('input,textarea,button.kb-ref')
          ?.focus()
    })
  }
  currentInsert.current = insert
  const cancelReading = () => {
    processing.current = undefined
    queue.current = []
    setBusy(false)
    onReading?.(false)
  }
  const takeFiles = async (files: File[], kind: Media = 'attachment', point?: Menu) => {
    if (!files.length || locked) return
    queue.current.push({ files, kind, point })
    if (processing.current) return
    const token = Symbol()
    processing.current = token
    setFileError(false)
    setBusy(true)
    onReading?.(true)
    while (queue.current.length && processing.current === token) {
      const job = queue.current.shift()!
      try {
        if (job.files.length > 100 || job.files.reduce((n, f) => n + f.size, 0) > 24 * 1024 * 1024) throw Error()
        const list = []
        for (const file of job.files) {
          list.push(await prepareFile(file, job.kind))
          if (!live.current || processing.current !== token) return
        }
        const uploads = [...(latest.current.uploads ?? []), ...list.map((x) => x.upload)]
        if (uploads.length > 100 || uploads.reduce((n, u) => n + u.dataBase64.length, 0) > 32 * 1024 * 1024)
          throw Error()
        currentInsert.current?.(
          list.map((x) => x.b),
          { uploads },
          job.point ?? { after: '' },
        )
      } catch {
        if (live.current && processing.current === token) setFileError(true)
      }
    }
    if (processing.current === token) cancelReading()
  }
  const choose = (type: Choice) => {
    if (type === 'page' || type === 'project' || type === 'contact' || type === 'library') {
      setMenu({ after: '', ...menu, kind: type })
      return
    }
    if (type === 'attachment' || type === 'image' || type === 'audio' || type === 'video') {
      requested.current = type
      if (picker.current) {
        picker.current.accept = allowedMedia[type]
        picker.current.click()
      }
      return
    }
    insert([block(type)])
  }
  const popup = menu && !locked && (
    <div ref={menuList} className="kb-menu" onKeyDown={menuKeys}>
      {menu.kind && (
        <div className="kb-row">
          {(['page', 'contact', 'library', 'project'] as const).map((kind) => (
            <button
              key={kind}
              aria-pressed={menu.kind === kind}
              onClick={() => {
                setQuery('')
                setMenu({ ...menu, kind })
              }}
            >
              {names[kind][zh ? 0 : 1]}
            </button>
          ))}
        </div>
      )}
      {menu.kind && (
        <input
          autoFocus
          className="hub-input"
          value={query}
          aria-label={zh ? '搜索引用对象' : 'Find a reference'}
          placeholder={zh ? '输入名称筛选' : 'Filter by name'}
          onChange={(e) => setQuery(e.target.value)}
        />
      )}
      <div role="listbox" aria-label={zh ? '可插入的块' : 'Available blocks'}>
        {menu.kind
          ? choices
              .filter((c) => [c.name, c.context].join(' ').toLowerCase().includes(query.trim().toLowerCase()))
              .map((c) => (
                <button
                  key={c.id}
                  role="option"
                  aria-selected={false}
                  onClick={() => {
                    const b = block('paragraph')
                    insert([b], { references: [...refs, { blockId: b.id, kind: menu.kind!, targetId: c.id }] })
                  }}
                >
                  {c.name}
                  <small>
                    {c.context} · {c.id}
                  </small>
                </button>
              ))
          : (Object.keys(names) as Choice[]).map((key) => (
              <button key={key} role="option" aria-selected={false} onClick={() => choose(key)}>
                {names[key][zh ? 0 : 1]}
              </button>
            ))}
      </div>
      {menu.kind &&
        !choices.some((c) => [c.name, c.context].join(' ').toLowerCase().includes(query.trim().toLowerCase())) && (
          <small>{zh ? '没有可用对象' : 'No matches'}</small>
        )}
      <button onClick={() => setMenu(undefined)}>{zh ? '取消' : 'Cancel'}</button>
    </div>
  )

  const textBox = (text: string, b?: KnowledgeBlock) => (
    <textarea
      className={b ? 'kb-text' : 'kb-plain'}
      rows={b ? Math.min(16, text.split('\n').length) : 14}
      placeholder={zh ? '开始写作… 输入 / 插入块' : 'Start writing… Type / to insert a block'}
      aria-label={b ? names[b.type][zh ? 0 : 1] : zh ? '正文' : 'Body'}
      value={text}
      readOnly={locked}
      onCompositionStart={() => {
        composing.current = true
        setMenu(undefined)
      }}
      onCompositionEnd={() => {
        composing.current = false
      }}
      onKeyDown={menuKeys}
      onChange={(e) => {
        const value = e.target.value
        if (b) edit({ blocks: replace(blocks, b.id, (old) => [{ ...old, text: value }]) })
        else edit({ content: value })
        if (composing.current || (e.nativeEvent as InputEvent).isComposing) return
        const marker = value.endsWith('[[') ? '[[' : /(?:^|\s)@$/.test(value) ? '@' : undefined
        if (marker) {
          setQuery('')
          setMenu({ after: b?.id ?? '', slash: value.length, kind: marker === '[[' ? 'page' : 'contact', marker })
        } else if (slash.test(value)) open(b?.id, value.length)
        else if (menu) setMenu(undefined)
      }}
    />
  )
  const render = (items: KnowledgeBlock[], parent?: KnowledgeBlock, depth = 1): React.ReactNode =>
    items.map((b, i) => {
      const collapsed = locked ? (folds.get(b.id) ?? b.collapsed) : b.collapsed
      const update = (patch: Partial<KnowledgeBlock>) =>
        edit({ blocks: replace(blocks, b.id, (old) => [{ ...old, ...patch }]) })
      const move = (from: number, to: number) => {
        if (from < 0 || to < 0 || to >= items.length || to === from) return
        const ordered = items.slice()
        ordered.splice(to, 0, ...ordered.splice(from, 1))
        edit({ blocks: parent ? replace(blocks, parent.id, (p) => [{ ...p, children: ordered }]) : ordered })
      }
      const remove = () => {
        const next = replace(blocks, b.id, () => [])
        const kept = new Set(allBlocks(next).map((c) => c.id))
        edit({
          blocks: next.length ? next : [block('paragraph')],
          references: refs.filter((r) => kept.has(r.blockId)),
          uploads: input.uploads?.filter((u) => kept.has(u.blockId)) ?? [],
        })
      }
      const drop = (e: DragEvent) => {
        if (!dragging.current || locked) return
        e.preventDefault()
        e.stopPropagation()
        move(
          items.findIndex((c) => c.id === dragging.current),
          i,
        )
        dragging.current = ''
      }
      const linked = refs.filter((r) => r.blockId === b.id)
      return (
        <div
          key={b.id}
          id={'kb-' + b.id}
          className={'kb-block kb-' + b.type}
          onDragOver={(e) => {
            if (dragging.current) e.preventDefault()
          }}
          onDrop={drop}
        >
          {!locked && (
            <div className="kb-row kb-tools">
              <button
                draggable
                onDragStart={(e) => {
                  dragging.current = b.id
                  e.dataTransfer.setData('text/plain', names[b.type][zh ? 0 : 1])
                }}
                onDragEnd={() => {
                  dragging.current = ''
                }}
                aria-label={zh ? '拖动排序' : 'Drag to reorder'}
                onKeyDown={(e) => {
                  if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
                    e.preventDefault()
                    move(i, i + (e.key === 'ArrowDown' ? 1 : -1))
                  }
                }}
              >
                <GripVertical size={14} />
              </button>
              <small>{names[b.type][zh ? 0 : 1]}</small>
              <button aria-label={zh ? '上移块' : 'Move block up'} disabled={!i} onClick={() => move(i, i - 1)}>
                <ArrowUp size={14} />
              </button>
              <button
                aria-label={zh ? '下移块' : 'Move block down'}
                disabled={i === items.length - 1}
                onClick={() => move(i, i + 1)}
              >
                <ArrowDown size={14} />
              </button>
              <button aria-label={zh ? '在下方插入块' : 'Insert below'} onClick={() => open(b.id)}>
                <Plus size={14} />
              </button>
              <button aria-label={zh ? '删除块' : 'Delete block'} onClick={remove}>
                <X size={14} />
              </button>
            </div>
          )}
          {b.type === 'heading' && !locked && (
            <select
              className="hub-input"
              aria-label={zh ? '标题层级' : 'Heading level'}
              value={b.level ?? 1}
              onChange={(e) => update({ level: Number(e.target.value) })}
            >
              {[1, 2, 3, 4, 5, 6].map((level) => (
                <option key={level} value={level}>
                  H{level}
                </option>
              ))}
            </select>
          )}
          {b.type === 'checklist' && (
            <input
              type="checkbox"
              aria-label={zh ? '完成' : 'Completed'}
              checked={!!b.checked}
              disabled={readOnly}
              onChange={() => update({ checked: !b.checked })}
            />
          )}
          {b.type === 'toggle' && (
            <div className="kb-row">
              <button
                aria-label={collapsed ? (zh ? '展开内容' : 'Expand content') : zh ? '收起内容' : 'Collapse content'}
                aria-expanded={!collapsed}
                onClick={() =>
                  locked ? setFolds((old) => new Map(old).set(b.id, !collapsed)) : update({ collapsed: !collapsed })
                }
              >
                {collapsed ? '▸' : '▾'}
              </button>
              {!locked && depth < 12 && (
                <button
                  onClick={() =>
                    update({ collapsed: false, children: [...(b.children ?? []), block('paragraph')] })
                  }
                >
                  {zh ? '添加子段落' : 'Add child paragraph'}
                </button>
              )}
            </div>
          )}
          {b.attachmentName && (
            <Attachment
              key={JSON.stringify([state.revision, b.attachmentPath, versionId])}
              session={session}
              spaceId={state.spaceId}
              expectedRevision={state.revision}
              versionId={versionId}
              pageId={page.id}
              block={b}
              zh={zh}
              dataBase64={input.uploads?.find((u) => u.blockId === b.id)?.dataBase64}
            />
          )}
          {linked.map((ref) => {
            const name = labels.get(JSON.stringify([b.id, ref.kind, ref.targetId]))
            return (
              <button
                key={ref.kind + ':' + ref.targetId}
                className="hub-btn kb-ref"
                disabled={!name || !!versionId}
                onClick={() => follow(ref)}
              >
                {names[ref.kind][zh ? 0 : 1]} · {name ?? (zh ? '引用失联' : 'Unavailable reference')}
              </button>
            )
          })}
          {b.type === 'divider' ? (
            <hr />
          ) : b.type === 'table' ? (
            <Table rows={b.rows ?? []} set={(rows) => update({ rows })} readOnly={locked} zh={zh} />
          ) : (
            (b.text || (!linked.length && !b.attachmentName)) &&
            (preview ? (
              b.type === 'code' ? (
                <CodePreview text={b.text} />
              ) : (
                <Markdown draftContent={b.text} readOnly handleToggleCheckboxLine={() => {}} />
              )
            ) : (
              textBox(b.text, b)
            ))
          )}
          {b.children && !collapsed && render(b.children, b, depth + 1)}
          {menu?.after === b.id && popup}
        </div>
      )
    })

  return (
    <div
      className="kb-area"
      data-search-dirty={busy}
      onPaste={(e) => {
        if (locked) return
        const files = Array.from(e.clipboardData.files ?? [])
        if (files.length) {
          e.preventDefault()
          void takeFiles(files)
          return
        }
        if (e.clipboardData.getData('text/html') && e.target instanceof HTMLTextAreaElement) {
          const payload = captureTransfer(e.clipboardData, true)[0]
          if (payload?.type === 'text') {
            e.preventDefault()
            e.target.setRangeText(payload.content, e.target.selectionStart, e.target.selectionEnd, 'end')
            e.target.dispatchEvent(new Event('input', { bubbles: true }))
          }
        }
      }}
      onDragOver={(e) => {
        if (!locked && e.dataTransfer.types.includes('Files')) e.preventDefault()
      }}
      onDrop={(e) => {
        if (locked || !e.dataTransfer.files.length) return
        e.preventDefault()
        void takeFiles(Array.from(e.dataTransfer.files))
      }}
    >
      {!locked && (
        <div className="kb-row kb-insert">
          <button className="hub-btn" onClick={() => open()}>
            <Plus size={14} />
            {zh ? '插入块' : 'Insert block'}
          </button>
          <button className="hub-btn" disabled={busy} onClick={() => choose('attachment')}>
            {zh ? '添加附件' : 'Attach file'}
          </button>
          <input
            type="file"
            ref={picker}
            multiple
            hidden
            onChange={(e) => {
              const files = Array.from(e.target.files ?? [])
              e.target.value = ''
              void takeFiles(files, requested.current, menu)
            }}
          />
          {busy && (
            <>
              <span role="status">
                {zh ? '正在读取附件，请完成后再切页或保存' : 'Reading attachments. Wait before leaving or saving.'}
              </span>
              <button className="hub-btn" onClick={cancelReading}>
                {zh ? '取消读取' : 'Cancel reading'}
              </button>
            </>
          )}
          {fileError && (
            <span role="alert">
              {zh ? '无法插入，请检查文件格式与大小（每件 6 MiB）' : 'Check the file format and size (6 MiB each)'}
            </span>
          )}
        </div>
      )}
      {menu?.after === '' && popup}
      {blocks.length ? (
        render(blocks)
      ) : preview ? (
        <Markdown
          draftContent={input.content ?? ''}
          readOnly={readOnly}
          handleToggleCheckboxLine={(n) =>
            edit({
              content: input.content
                ?.split('\n')
                .map((line, i) =>
                  i === n ? line.replace(/\[([ xX])\]/, (_, x) => (x === ' ' ? '[x]' : '[ ]')) : line,
                )
                .join('\n'),
            })
          }
        />
      ) : (
        textBox(input.content ?? '')
      )}
    </div>
  )
}
