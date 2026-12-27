import { KnowledgeClose, type FlushResult } from './useKnowledgeClose'
import { block } from './blocks'
import { useContext, useEffect, useLayoutEffect, useRef, useState } from 'react'
import type { HubKnowledgeInput, HubKnowledgePage, KnowledgeBlock } from '../../bridge/hub'
import {
  clearKnowledgeDraft,
  readKnowledgeDrafts,
  saveKnowledgeDraft,
  type KnowledgeDraft,
} from '../../bridge/hubKnowledge'
import type { EditorProps } from './KnowledgeEditor'

type Local = Omit<KnowledgeDraft, 'updatedAt'>
export function allBlocks(blocks: KnowledgeBlock[]): KnowledgeBlock[] {
  return blocks.flatMap((block) => [block, ...allBlocks(block.children ?? [])])
}
function body(page: HubKnowledgePage): HubKnowledgeInput {
  const { id, title, icon, cover, content, blocks, references, favorite } = page
  return {
    id,
    title,
    icon,
    cover,
    favorite,
    ...(blocks?.length
      ? {
          blocks,
          references: references?.map(({ blockId, kind, targetId }) => ({ blockId, kind, targetId })) ?? [],
        }
      : { content }),
  }
}

// 编辑期间有新输入时，仅把已发布的附件键交给下一次保存。
function acceptAssets(input: HubKnowledgeInput, saved: HubKnowledgePage) {
  const paths = new Map(allBlocks(saved.blocks ?? []).map((b) => [b.id, b.attachmentPath]))
  const visit = (blocks: KnowledgeBlock[]): KnowledgeBlock[] =>
    blocks.map((b) => ({
      ...b,
      ...(paths.get(b.id) ? { attachmentPath: paths.get(b.id) } : {}),
      ...(b.children ? { children: visit(b.children) } : {}),
    }))
  if (!input.blocks || !input.uploads?.length) return input
  return { ...input, blocks: visit(input.blocks), uploads: input.uploads.filter((u) => !paths.get(u.blockId)) }
}

export function useKnowledgeDraft({
  page,
  state,
  session,
  readOnly,
  leave,
  navigation,
  created,
  onUpsertPage,
  suspended,
}: EditorProps) {
  const gate = useContext(KnowledgeClose)
  const [local, setLocal] = useState<Local>()
  const [drafts, setDrafts] = useState<KnowledgeDraft[]>([])
  const [backupError, setBackupError] = useState(false)
  const [saving, setSaving] = useState(false)
  const [failed, setFailed] = useState(false)
  type DiscardState = 'pending' | 'failed'
  const [uncleared, setUncleared] = useState(false)
  const [discarding, setDiscarding] = useState<DiscardState>()
  const discardingRef = useRef<DiscardState | undefined>(undefined)
  function markDiscard(stage?: DiscardState) {
    discardingRef.current = stage
    setDiscarding(stage)
  }
  const [reviewNeeded, requestReview] = useState(false)
  // 原生关闭事件可紧跟投递或输入事件，不能等待下一帧渲染后再判断。
  const busyInput = useRef({ reading: false, composing: false })
  const [reading, showReading] = useState(false)
  const [composing, showComposing] = useState(false)
  const setReading = (active: boolean) => {
    busyInput.current.reading = active
    showReading(active)
  }
  const setComposing = (active: boolean) => {
    busyInput.current.composing = active
    showComposing(active)
  }
  const current = useRef<Local | undefined>(undefined)
  const pending = useRef<Promise<boolean> | undefined>(undefined)
  const initial = useRef({ spaceId: state.spaceId, pageId: page.id }).current
  const queue = useRef(Promise.resolve())
  const sent = useRef('')
  const failedBackup = useRef<Local | undefined>(undefined)
  // 编辑序号用于识别本地输入，写入序号还包括离开前对同一份正文重新落盘的次数。
  const written = useRef(new Map<string, { seq: number; edit: number }>())
  const acceptedRevision = useRef<number | undefined>(undefined)
  const alive = useRef(true)
  const input = local?.input ?? body(page)
  const stale = !!local && local.baseRevision !== state.revision && !saving
  const update = (next?: Local) => {
    current.current = next
    if (next) setUncleared(false)
    setLocal(next)
  }
  const edit = (fields: HubKnowledgeInput) => {
    if (readOnly || discardingRef.current || (gate.blocked() && !busyInput.current.reading)) return
    navigation.current++
    const old = current.current
    update({
      draftId: old?.draftId ?? crypto.randomUUID(),
      baseRevision: old?.baseRevision ?? state.revision,
      seq: (old?.seq ?? 0) + 1,
      input: { ...(old?.input ?? body(page)), ...fields },
    })
    if (!reviewNeeded) setFailed(false)
  }
  const persist = (draft?: Local, force = false) => {
    if (!draft || readOnly || discardingRef.current) return
    const token = draft.draftId + ':' + draft.seq
    if (sent.current === token && (!force || written.current.get(draft.draftId)?.edit !== draft.seq)) return
    sent.current = token
    queue.current = queue.current
      .then(async () => {
        const seq = Math.max(draft.seq, (written.current.get(draft.draftId)?.seq ?? 0) + 1)
        const saved = await saveKnowledgeDraft(session, { ...initial, ...draft, seq })
        if (saved.draftId !== draft.draftId || saved.seq !== seq) throw Error()
        written.current.set(saved.draftId, { seq, edit: draft.seq })
        if (failedBackup.current === draft) failedBackup.current = undefined
        setBackupError(false)
      })
      .catch(() => {
        if (sent.current === token) {
          sent.current = ''
          failedBackup.current = draft
        }
        setBackupError(true)
      })
  }
  const clear = ({ draftId, seq }: Local, localCopy = false, onDiscard?: (ok: boolean) => void) => {
    queue.current = queue.current
      .then(async () => {
        // 排在所有已发出的保存之后，只清本窗口收到回执的序号，绝不猜测其他窗口的新序号。
        const savedSeq = localCopy ? written.current.get(draftId)?.seq : seq
        if (savedSeq === undefined) return onDiscard?.(true)
        if (!(await clearKnowledgeDraft(session, { ...initial, draftId, seq: savedSeq }))) throw Error()
        written.current.delete(draftId)
        setDrafts((old) => old.filter((d) => d.draftId !== draftId || d.seq !== savedSeq))
        onDiscard?.(true)
      })
      .catch(() => {
        if (onDiscard) onDiscard(false)
        else setBackupError(true)
      })
  }
  useEffect(() => {
    let active = true
    alive.current = true
    if (!readOnly)
      void readKnowledgeDrafts(session, initial)
        .then(({ drafts }) => {
          if (active)
            setDrafts(drafts.filter((d) => d.input.id === page.id && d.draftId !== current.current?.draftId))
        })
        .catch(() => {
          if (active) setBackupError(true)
        })
    return () => {
      active = false
      alive.current = false
      // 已失败的同一稿只允许用户主动重试，不能在卸载或旧防抖计时器里补发。
      if (current.current !== failedBackup.current) persist(current.current)
    }
  }, [session, readOnly, initial])
  useEffect(() => {
    const timer = setTimeout(() => {
      if (current.current === local && failedBackup.current !== local) persist(local)
    }, 150)
    return () => clearTimeout(timer)
  }, [local])

  const flush = useRef<() => Promise<FlushResult>>(async () => 'ready')
  flush.current = async () => {
    if (discardingRef.current) return 'clearing'
    if (busyInput.current.reading) return 'reading'
    if (busyInput.current.composing) return 'editing'
    const snapshot = current.current
    // 别窗可能已经清掉上次确认的副本。仅合并仍在途的同版写，已有回执时用更高序号重新确认。
    persist(snapshot, true)
    await queue.current
    if (discardingRef.current) return 'clearing'
    if (busyInput.current.reading) return 'reading'
    if (busyInput.current.composing || (current.current !== snapshot && current.current)) return 'editing'
    if (!current.current) return 'ready'
    return snapshot &&
      sent.current === snapshot.draftId + ':' + snapshot.seq &&
      written.current.get(snapshot.draftId)?.edit === snapshot.seq
      ? 'ready'
      : 'failed'
  }
  useLayoutEffect(() => gate.attach(() => flush.current()), [gate.attach])
  useLayoutEffect(() => {
    gate.onDirty?.(!!local || reading || composing)
    return () => gate.onDirty?.(false)
  }, [gate.onDirty, !!local, reading, composing])

  const save = (label?: string): Promise<boolean> => {
    if (discardingRef.current || gate.blocked() || busyInput.current.reading || busyInput.current.composing)
      return Promise.resolve(false)
    if (pending.current) return pending.current
    const draft = current.current
    if (!draft && !label) return Promise.resolve(true)
    const data = draft?.input ?? input
    if (readOnly || suspended || composing || !data.title?.trim() || stale) return Promise.resolve(false)
    persist(draft)
    setSaving(true)
    const request = onUpsertPage(
      { ...data, ...(label ? { saveVersionLabel: label } : {}) },
      draft?.baseRevision ?? state.revision,
    )
      .then((next) => {
        const saved = next?.knowledgePages.find((p) => p.id === page.id && p.trashedAt === null)
        if (!next || !saved || next.knowledgePageId !== page.id) {
          setFailed(true)
          return false
        }
        const now = current.current
        if (now === draft) {
          acceptedRevision.current = next.revision
          update()
          if (draft) clear(draft, true)
          setFailed(false)
          requestReview(false)
          return true
        }
        if (now && next.revision === (draft?.baseRevision ?? state.revision) + 1) {
          const fresh = {
            ...now,
            baseRevision: next.revision,
            seq: now.seq + 1,
            input: acceptAssets(now.input, saved),
          }
          update(fresh)
          if (!alive.current) persist(fresh)
        }
        return false
      })
      .catch(() => {
        setFailed(true)
        return false
      })
      .finally(() => {
        setSaving(false)
        pending.current = undefined
      })
    pending.current = request
    return request
  }
  useEffect(() => {
    if (!local || discarding || failed || stale || saving || composing || suspended || reading || gate.frozen)
      return
    const timer = setTimeout(() => void save(), 950)
    return () => clearTimeout(timer)
  }, [local, discarding, failed, stale, saving, composing, suspended, reading, gate.frozen])
  useLayoutEffect(() => {
    created.current = (revision) => {
      const latest = current.current
      if (alive.current && latest && latest.baseRevision === state.revision && revision === state.revision + 1) {
        update({ ...latest, seq: latest.seq + 1, baseRevision: revision })
      }
    }
    leave.current = () => (failed || reviewNeeded ? Promise.resolve(false) : save())
    return () => {
      leave.current = async () => true
    }
  })
  function recover(draft: KnowledgeDraft) {
    if (readOnly || saving || current.current) return
    navigation.current++
    update({
      draftId: crypto.randomUUID(),
      seq: 1,
      baseRevision: state.revision,
      input:
        page.blocks?.length && !draft.input.blocks?.length && typeof draft.input.content === 'string'
          ? {
              ...draft.input,
              id: page.id,
              content: undefined,
              blocks: [block('paragraph', draft.input.content)],
              references: [],
              uploads: [],
            }
          : { ...draft.input, id: page.id },
    })
    requestReview(true)
    setFailed(true) // 旧草稿必须先核对再手动发布。
  }
  function releaseInput(discarded: Local, leftBehind: boolean) {
    if (current.current !== discarded) return
    // 仅释放当前输入。清理失败的原副本仍归本机管理，不再补发保存或清理。
    navigation.current++
    failedBackup.current = undefined
    update()
    markDiscard()
    setUncleared(leftBehind)
    setFailed(false)
    requestReview(false)
    setBackupError(false)
  }
  return {
    input,
    frozen: gate.frozen,
    acceptedRevision,
    edit,
    save,
    saving,
    failed,
    reviewNeeded,
    stale,
    dirty: !!local,
    backupError,
    drafts,
    recover,
    clear,
    reading,
    setReading,
    setComposing,
    discarding,
    uncleared,
    abandonWindowInput: () => {
      if (discardingRef.current === 'failed' && current.current && !gate.blocked()) {
        releaseInput(current.current, true)
      }
    },
    continueEditing: () => {
      if (discardingRef.current === 'failed') markDiscard()
    },
    discard: () => {
      const discarded = current.current
      if (
        !discarded ||
        pending.current ||
        discardingRef.current === 'pending' ||
        gate.blocked() ||
        busyInput.current.reading ||
        busyInput.current.composing
      )
        return
      navigation.current++
      markDiscard('pending')
      clear(discarded, true, (ok) => {
        if (!ok) {
          markDiscard('failed')
          return
        }
        releaseInput(discarded, false)
      })
    },
  }
}
