import { OfficeLocation } from '../office/Office'
import { useContext, useCallback, useLayoutEffect, useRef, useState } from 'react'
import { hubProjectFilePreview, type HubFilePreviewReply, type HubResolvedTarget } from '../../bridge/hub'
import { pinExcerpt, readExcerpt, validVersion, type Capture, type EvidenceReply } from '../../bridge/hubExcerpt'
import type { InboxProps } from '../inbox/useInbox'
import { initial, lineSelection, position } from './anchors'
import { SourcePanel } from './SourcePanel'

// 浏览器可播放的格式多于当前可核验时长的封装，具体编码和区间仍由宿主核验。
const timedFormats = new Set(['mp4', 'm4v', 'mov', 'm4a', 'wav'])

type CreateProps = {
  session: string
  proof: HubResolvedTarget
  reply: HubFilePreviewReply
  save: InboxProps['save']
  zh: boolean
  busy: boolean
  point: () => { x: number; y: number }
  done: (id: string) => void
  reject: (code: string) => void
}
export function CaptureButton({ session, proof, reply, save, zh, busy, point, done, reject }: CreateProps) {
  const location = useContext(OfficeLocation)
  const [open, toggle] = useState(false)
  const selected = useRef<Capture | null | undefined>(undefined)
  const [error, showError] = useState('')
  if ((reply.kind === 'audio' || reply.kind === 'video') && !timedFormats.has(reply.ext.toLowerCase())) {
    return (
      <small role="status" className="excerpt-format">
        {zh ? '此格式暂不支持区间摘录。' : 'Time-range excerpts are not available for this format.'}
      </small>
    )
  }
  const version = reply.sourceVersion
  if (!validVersion(version) || !initial(reply)) return null
  const pin = async (capture: Capture) => {
    const cardId = crypto.randomUUID()
    const input = { ...capture, ...point(), cardId }
    showError('')
    const ok = await save(
      proof.revision,
      (guard) => pinExcerpt(session, proof, version, input, guard),
      (code) => {
        reject(code)
        if (capture.anchor.type === 'mediaTimeRange' && code === 'INVALID_INPUT') {
          showError(
            zh
              ? '无法核验媒体时长或所选时段，请检查编码和起止时间。'
              : 'Cannot verify the media duration or selected range. Check the codec and start and end times.',
          )
          return
        }
        showError(
          code === 'SOURCE_CHANGED'
            ? zh
              ? '来源已变化，请重新打开预览。'
              : 'Source changed. Reopen the preview.'
            : zh
              ? '保存失败，请核对来源和摘录范围。'
              : 'Could not save. Check the source and range.',
        )
      },
    )
    if (ok) done(cardId)
  }
  const capture = (button: HTMLButtonElement) => {
    if (location) return { anchor: location, excerpt: '' }
    const el =
      button.closest('.hub-preview-drawer')?.querySelector<HTMLElement>('.hub-preview-text-pre,.hub-preview-md') ??
      null
    return lineSelection(el, reply.text ?? '')
  }
  return (
    <>
      <button
        className="hub-btn excerpt-start"
        disabled={busy}
        onMouseDown={(e) => {
          // 普通文本应在按钮夺取焦点前读取划选，办公页码则等待输入框失焦后提交。
          if (!location) selected.current = capture(e.currentTarget)
        }}
        onClick={(e) => {
          if (location || !e.detail) selected.current = capture(e.currentTarget)
          e.currentTarget.closest('.hub-preview-drawer')?.querySelector<HTMLMediaElement>('video,audio')?.pause()
          showError('')
          toggle(true)
        }}
      >
        {zh ? '摘录到画布' : 'Pin excerpt'}
      </button>
      {open && (
        <SourcePanel
          session={session}
          proof={proof}
          reply={reply}
          zh={zh}
          selection={selected.current}
          close={() => toggle(false)}
          busy={busy}
          error={error}
          pin={pin}
        />
      )}
    </>
  )
}

type Props = {
  session: string
  spaceId: string
  projectId: string
  revision: number
  cardId: string
  roots: Set<string>
  zh: boolean
}
export function CanvasExcerpt({ session, spaceId, projectId, revision, cardId, roots, zh }: Props) {
  const [detail, show] = useState<EvidenceReply>()
  const [preview, locate] = useState<HubFilePreviewReply>()
  const [busy, wait] = useState(false)
  const ticket = useRef(0)
  const clear = useCallback(() => {
    ticket.current++
    show(undefined)
    locate(undefined)
    wait(false)
  }, [])
  const reload = useCallback(
    async (jump = false) => {
      const turn = ++ticket.current
      wait(true)
      try {
        const d = await readExcerpt(session, { spaceId, projectId, expectedRevision: revision, cardId })
        if (turn !== ticket.current) return
        if (d.status === 'current' && !roots.has(d.target.folderId)) throw Error()
        if (!jump || d.status !== 'current') {
          show(d)
          return
        }
        const { folderId, relPath, stableId, catalogRevision } = d.target
        const reply = await hubProjectFilePreview(session, projectId, folderId, relPath, {
          spaceId,
          expectedRevision: revision,
          stableId,
          catalogRevision,
        })
        if (turn !== ticket.current) return
        if (
          reply.folderId !== folderId ||
          JSON.stringify(reply.relPath) !== JSON.stringify(relPath) ||
          reply.name !== relPath.at(-1)
        )
          throw Error()
        if (reply.sourceVersion !== d.sourceVersion) {
          show({ ...d, status: 'changed' })
          return
        }
        show(d)
        locate(reply)
      } catch {
        if (turn === ticket.current) show({ status: 'unavailable' })
      } finally {
        if (turn === ticket.current) wait(false)
      }
    },
    [session, spaceId, projectId, revision, cardId, roots],
  )
  useLayoutEffect(() => {
    const refresh = () => {
      clear()
      void reload()
    }
    const changed = (event: Event) => {
      const detail = (event as CustomEvent).detail
      if (detail?.spaceId === spaceId && detail.projectId === projectId && roots.has(detail.folderId)) refresh()
    }
    refresh()
    window.addEventListener('folderweave-hub-roots-changed', clear)
    window.addEventListener('folderweave-hub-file-changed', changed)
    window.addEventListener('focus', refresh)
    return () => {
      ticket.current++
      window.removeEventListener('folderweave-hub-roots-changed', clear)
      window.removeEventListener('folderweave-hub-file-changed', changed)
      window.removeEventListener('focus', refresh)
    }
  }, [reload, clear, spaceId, projectId, roots])
  const t = (cn: string, en: string) => (zh ? cn : en)
  return (
    <div className="excerpt-card">
      {!detail ? (
        <span role="status">{t('正在核实…', 'Checking…')}</span>
      ) : detail.status === 'current' || detail.status === 'changed' ? (
        <>
          <strong>
            {detail.status === 'current'
              ? detail.target.relPath.at(-1)
              : t('来源已变化，请复核原件。', 'Source changed. Check original.')}
          </strong>
          <small>
            {position(detail.anchor, zh)} · {t('摘录版本', 'Captured version')}{' '}
            {detail.capturedVersion.slice(0, 10)}
          </small>
          {detail.imageDataUrl && <img src={detail.imageDataUrl} alt={t('摘录区域', 'Excerpt region')} />}
          {detail.excerpt && <div className="excerpt-text">{detail.excerpt}</div>}
          {detail.status === 'current' && (
            <>
              <button className="hub-btn" disabled={busy} onClick={() => void reload(true)}>
                {t('回到来源', 'Go to source')}
              </button>
              {preview && (
                <SourcePanel
                  session={session}
                  proof={detail.target}
                  reply={preview}
                  evidence={detail}
                  zh={zh}
                  close={() => locate(undefined)}
                />
              )}
            </>
          )}
        </>
      ) : (
        <span>
          {detail.status === 'missing' ? t('原件失联', 'Source missing') : t('来源不可用', 'Source unavailable')}
        </span>
      )}
      {detail && detail.status !== 'current' && (
        <button className="hub-btn" disabled={busy} onClick={() => void reload()}>
          {t('重新核实', 'Recheck')}
        </button>
      )}
    </div>
  )
}
