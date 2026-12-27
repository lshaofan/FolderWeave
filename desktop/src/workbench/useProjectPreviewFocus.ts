import { useLayoutEffect, useRef, useState } from 'react'

/** 窄窗侧览覆盖工作区但保留原画布尺寸和视口。关闭时按当前根与逐级父目录还焦。 */
export function useProjectPreviewFocus(visible: boolean, path: string[] | undefined, active: boolean) {
  const workspace = useRef<HTMLDivElement>(null)
  const [media] = useState(() => window.matchMedia?.('(max-width: 1039px)'))
  const [narrow, setNarrow] = useState(!!media?.matches)
  const returnPath = useRef<string[] | undefined>(undefined)
  const exclusive = narrow && visible && active
  useLayoutEffect(() => {
    if (!media) return
    const update = () => setNarrow(media.matches)
    media.addEventListener('change', update)
    return () => media.removeEventListener('change', update)
  }, [media])

  useLayoutEffect(() => {
    const panel = workspace.current?.querySelector<HTMLElement>('.hub-preview-drawer')
    if (panel && exclusive) {
      panel.tabIndex = -1
      panel.focus({ preventScroll: true })
    }
  }, [exclusive])

  useLayoutEffect(() => {
    const area = workspace.current
    if (!area || !active) {
      returnPath.current = undefined
      return
    }
    if (visible) {
      returnPath.current = path
      return
    }
    const previous = returnPath.current
    if (!previous) return
    returnPath.current = undefined
    const nodes = Array.from(area.querySelectorAll<HTMLElement>('[data-preview-path], button[data-nav-path]:not(:disabled)'))
    for (let length = previous.length; length > 0; length--) {
      const expected = JSON.stringify(previous.slice(0, length))
      const target = nodes.find(el => (el.dataset.navPath ?? el.dataset.previewPath) === expected)
      if (target) {
        target.focus({ preventScroll: true })
        return
      }
    }
    area.querySelector<HTMLElement>('.hub-thumbs-bar select, .hub-thumbs-crumb, .hub-pcanvas-stage')?.focus({ preventScroll: true })
  })
  return { workspace, exclusive }
}
