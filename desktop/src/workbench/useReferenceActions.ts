import { useLayoutEffect, useRef, type DragEvent } from 'react'
import { errorCode } from '../bridge/errors'
import {
  hubTargetResolve, type CanvasEndpoint, type HubCanvasFreeCard, type HubProjectCanvasMeta,
} from '../bridge/hub'
import type { ReferenceSource } from './projectContextMenus'

type Point = { x: number; y: number }

function position(cards: HubCanvasFreeCard[], topicKey: string | undefined, center: Point) {
  const topic = topicKey && cards.find(c => c.kind === 'topic' && c.id === topicKey.slice(topicKey.indexOf(':') + 1))
  const point = topic ? { x: topic.x, y: topic.y + 100 } : { ...center }
  while (cards.some(c => Math.abs(point.x - c.x) < 240 && Math.abs(point.y - c.y) < (c.kind === 'topic' ? 96 : 156))) {
    point.y += 160
  }
  return point
}

export function useReferenceActions(
  session: string, spaceId: string, projectId: string, revision: number, meta: HubProjectCanvasMeta,
  access: React.RefObject<Map<string, symbol>>, disabled: boolean, zh: boolean,
  save: (next: HubProjectCanvasMeta, revision: number) => Promise<boolean>,
  invalidate: (id: string, code: string) => void, toast: (s: string) => void,
  center: () => Point, focus: (id: string, origin: 'menu' | 'drop' | 'topic') => void,
) {
  const generations = useRef(new Map<string, symbol>())
  const alive = useRef(false)
  const current = useRef(revision)
  useLayoutEffect(() => {
    alive.current = true
    current.current = revision
    return () => { alive.current = false }
  }, [revision])

  // 在拖起时核实原件，松手时校验授权票据，宿主在落盘前再比对目录修订。
  function prepare(sources: ReferenceSource[]) {
    const tickets = sources.map(s => access.current.get(s.folderId))
    const versions = sources.map(s => generations.current.get(s.folderId))
    const valid = () => alive.current && current.current === revision && sources.every((s, i) =>
      !!tickets[i] && access.current.get(s.folderId) === tickets[i] && generations.current.get(s.folderId) === versions[i])
    const resolve = async () => {
      const targets: CanvasEndpoint[] = []
      for (const { folderId, kind, relPath } of sources) {
        if (!valid()) return
        try {
          const { stableId, catalogRevision } = await hubTargetResolve(session, {
            spaceId, projectId, folderId, kind, expectedRevision: revision, selector: { by: 'entry', relPath },
          })
          targets.push({ spaceId, projectId, folderId, kind, stableId, catalogRevision })
        } catch (err) {
          const code = String(errorCode(err))
          if (valid() && !['NOT_FOUND', 'AMBIGUOUS'].includes(code)) invalidate(folderId, code)
          return
        }
      }
      return targets
    }
    return { valid, result: resolve() }
  }

  const drag = useRef<ReturnType<typeof prepare> | null>(null)
  async function add(topicKey: string | undefined, prepared: ReturnType<typeof prepare>, base = meta, drop?: Point) {
    if (disabled) return false
    const targets = await prepared.result
    if (!targets?.length || !prepared.valid()) {
      if (alive.current) toast(zh ? '无法核实原件，请刷新目录后再试' : 'Cannot verify source. Refresh the folder.')
      return false
    }
    const freeCards = [...base.freeCards]
    let first = ''
    for (const reference of targets) {
      const id = crypto.randomUUID()
      first ||= id
      freeCards.push({
        id, ...(topicKey ? { topicKey } : {}), reference, kind: 'reference', title: '', content: '', color: '',
        ...position(drop ? freeCards.slice(base.freeCards.length) : freeCards, topicKey, drop ?? center()), createdAt: Date.now(),
      })
    }
    if (!await save({ ...base, freeCards }, revision)) return false
    focus(first, drop ? 'drop' : topicKey ? 'topic' : 'menu')
    return true
  }

  return {
    discardRoot: (id: string) => { generations.current.set(id, Symbol()) },
    prepare,
    begin: (items: ReferenceSource[]) => { drag.current = prepare(items) },
    // 入箱沿用拖起时的身份。拖放过程中目标被替换时，不能重新按名称核实新原件。
    pendingSources: () => drag.current,
    dropOnCanvas: (point: Point) => {
      const prepared = drag.current
      drag.current = null
      if (prepared?.valid()) void add(undefined, prepared, meta, point)
    },
    end: () => { drag.current = null },
    target: (key: string, setHover: (key: string | null) => void) => ({
      onDragOver(e: DragEvent) {
        if (disabled || !drag.current) return
        e.preventDefault()
        e.stopPropagation()
        e.dataTransfer.dropEffect = 'link'
        setHover(key)
      },
      onDragLeave() { setHover(null) },
      onDrop(e: DragEvent) {
        e.preventDefault()
        e.stopPropagation()
        setHover(null)
        const prepared = drag.current
        drag.current = null
        if (prepared) void add(key, prepared)
      },
    }),
    add: (key: string | undefined, items: ReferenceSource[], base = meta) => add(key, prepare(items), base),
  }
}
