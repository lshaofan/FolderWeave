import { useLayoutEffect, useRef, useState } from 'react'
import type { Anchor } from '../../bridge/hubExcerpt'
import type { HubFilePreviewReply } from '../../bridge/hub'
type Span = Extract<Anchor, { type: 'mediaTimeRange' }>
export function Media({
  p,
  a,
  zh,
  set,
  valid,
  reportDuration,
}: {
  p: HubFilePreviewReply
  a: Span
  zh: boolean
  set?: ((a: Span) => void) | undefined
  valid: boolean
  reportDuration: (ms: number | null | undefined) => void
}) {
  const player = useRef<HTMLVideoElement>(null)
  const [src, setSrc] = useState(p.streamUrl ?? undefined)
  useLayoutEffect(() => {
    reportDuration(undefined)
    if (p.streamUrl) {
      setSrc(p.streamUrl)
      return
    }
    if (!p.dataBase64 || !p.mimeType) {
      reportDuration(null)
      return
    }
    try {
      const url = URL.createObjectURL(
        new Blob([Uint8Array.from(atob(p.dataBase64), (c) => c.charCodeAt(0))], { type: p.mimeType }),
      )
      setSrc(url)
      return () => URL.revokeObjectURL(url)
    } catch {
      reportDuration(null)
    }
  }, [p, reportDuration])
  const inspect = (e: React.SyntheticEvent<HTMLMediaElement>) => {
    const el = e.currentTarget
    // 仅拿到容器时长还不能证明有可播放的数据。
    if (el.readyState < 2) return
    const ms = Math.floor(el.duration * 1000)
    reportDuration(!el.error && Number.isSafeInteger(ms) && ms > 0 ? ms : null)
  }
  useLayoutEffect(() => {
    if (!set && valid && player.current) player.current.currentTime = a.startMs / 1000
  }, [valid, set, a.startMs])
  const Player = p.kind === 'audio' ? 'audio' : 'video'
  return (
    <>
      {set && (
        <div className="excerpt-line">
          {(['startMs', 'endMs'] as const).map((k) => (
            <div key={k}>
              <label>
                {k === 'startMs' ? (zh ? '开始秒' : 'Start (s)') : zh ? '结束秒' : 'End (s)'}
                <input
                  type="number"
                  min="0"
                  step="0.001"
                  className="hub-input"
                  value={a[k] / 1000}
                  onChange={(e) => set({ ...a, [k]: Math.round(+e.target.value * 1000) })}
                />
              </label>
              <button
                className="hub-btn"
                onClick={() => set({ ...a, [k]: Math.round((player.current?.currentTime ?? 0) * 1000) })}
              >
                {k === 'startMs' ? (zh ? '设为起点' : 'Set start') : zh ? '设为终点' : 'Set end'}
              </button>
            </div>
          ))}
        </div>
      )}
      <Player
        controls={!!set || valid}
        preload="auto"
        src={src}
        ref={player}
        data-highlight={!set && valid ? '' : undefined}
        onLoadedData={inspect}
        onCanPlay={inspect}
        onDurationChange={inspect}
        onError={() => reportDuration(null)}
        onPlay={(e) => {
          const el = e.currentTarget
          if (!set && !valid) {
            el.pause()
            return
          }
          if (!set && (el.currentTime < a.startMs / 1000 || el.currentTime >= a.endMs / 1000))
            el.currentTime = a.startMs / 1000
        }}
        onTimeUpdate={(e) => {
          const el = e.currentTarget
          if (!set && valid && el.currentTime >= a.endMs / 1000 && !el.paused) el.pause()
        }}
      />
    </>
  )
}
