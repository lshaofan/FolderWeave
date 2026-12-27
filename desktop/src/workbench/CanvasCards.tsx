import { useEffect, useRef, useState, type RefObject } from 'react'
import { fitsImage } from '../graph/imageSize'
import { hubCanvasImageRead, type HubCanvasFreeCard } from '../bridge/hub'

type CardInput = Omit<HubCanvasFreeCard, 'id' | 'createdAt'>
function readImage(file: File) {
  return new Promise<string>((resolve, reject) => {
    const reader = new FileReader()
    reader.onload = () => typeof reader.result === 'string' ? resolve(reader.result) : reject()
    reader.onabort = reader.onerror = () => reject()
    reader.readAsDataURL(file)
  })
}

export async function readCaptureImage(file: File) {
  if (!['image/png', 'image/jpeg'].includes(file.type) || !file.size || file.size > 6 * 1024 * 1024) throw new Error()
  const imageDataUrl = await readImage(file)
  const format = file.type === 'image/png' ? 'png' : 'jpeg'
  const header = 'data:image/' + format + ';base64,'
  if (!imageDataUrl.startsWith(header) || !fitsImage(imageDataUrl.slice(header.length), format)) throw new Error()
  const image = new Image()
  image.src = imageDataUrl
  await image.decode()
  const { naturalWidth: width, naturalHeight: height } = image
  if (!width || !height || width > 8192 || height > 8192 || width * height > 16_777_216) throw new Error()
  return { imageDataUrl, format, content: imageDataUrl.slice(header.length) } as const
}

export function useCanvasPaste(
  stage: RefObject<HTMLElement | null>, enabled: boolean, zh: boolean,
  position: () => { x: number; y: number }, create: (card: CardInput) => Promise<boolean>, notify: (message: string) => void,
) {
  const alive = useRef(false)
  useEffect(() => {
    alive.current = true
    return () => { alive.current = false }
  }, [])
  useEffect(() => {
    if (!enabled) return
    const paste = async (event: ClipboardEvent) => {
      if (event.defaultPrevented || !event.clipboardData || !stage.current) return
      const el = event.target
      if (el instanceof Element && el !== document.body && (!stage.current.contains(el) ||
        el.closest('input, textarea, select, [contenteditable="true"], [role="textbox"]'))) return
      if (document.querySelector('[aria-modal="true"], [role="menu"]')) return
      const data = event.clipboardData
      const file = data.files?.[0] ?? Array.from(data.items ?? []).find(item => item.kind === 'file')?.getAsFile()
      const point = position()
      if (file) {
        if (!['image/png', 'image/jpeg'].includes(file.type) || !file.size || file.size > 6 * 1024 * 1024) {
          notify(zh ? '仅支持 6 MiB 以内的 PNG 或 JPEG 图片' : 'Paste a PNG or JPEG up to 6 MiB')
          return
        }
        event.preventDefault()
        try {
          const { imageDataUrl } = await readCaptureImage(file)
          if (alive.current && stage.current) await create({ ...point, kind: 'image', title: zh ? '粘贴的图片' : 'Pasted image',
            content: '', color: '', imageDataUrl })
        } catch {
          if (alive.current) notify(zh ? '图片读取失败，请重新粘贴' : 'Image could not be read. Paste again.')
        }
        return
      }
      // 只看这一次粘贴提供的纯文本，不解析 HTML、不请求网址或远端缩略图。
      const raw = data.getData('text/plain') || data.getData('text/uri-list')
      if (!raw?.trim()) return
      event.preventDefault()
      if (new TextEncoder().encode(raw).length > 64 * 1024) {
        notify(zh ? '文字超过 64 KiB，请缩短后再粘贴' : 'Text exceeds 64 KiB')
        return
      }
      const text = raw.trim()
      let url = false
      try {
        url = /^https?:\/\/\S+$/i.test(text) && !!new URL(text).hostname
      } catch { /* 非网址作为纯文本展示 */ }
      await create({ ...point, kind: url ? 'url' : 'text', content: url ? text : raw, color: '',
        title: url ? (zh ? '网址' : 'URL') : (zh ? '文本' : 'Text') })
    }
    window.addEventListener('paste', paste)
    return () => window.removeEventListener('paste', paste)
  }, [stage, enabled, zh, position, create, notify])
}

export function PrivateImage({ session, projectId, card, zh }: {
  session: string; projectId: string; card: HubCanvasFreeCard; zh: boolean
}) {
  const [url, setUrl] = useState<string>()
  const [failed, setFailed] = useState(false)
  const [attempt, setAttempt] = useState(0)
  useEffect(() => {
    if (!card.attachmentId) return
    let active = true
    setUrl(undefined)
    setFailed(false)
    void hubCanvasImageRead(session, projectId, card.id, card.attachmentId)
      .then(data => { if (active) setUrl(data) })
      .catch(() => { if (active) setFailed(true) })
    return () => { active = false }
  }, [session, projectId, card.id, card.attachmentId, attempt])
  if (failed) return <button type="button" className="hub-btn" onClick={() => setAttempt(n => n + 1)}>
    {zh ? '图片读取失败，重试' : 'Image unavailable. Retry'}
  </button>
  return url ? <img className="hub-private-image" alt={card.title} src={url} draggable={false} onError={() => setFailed(true)} />
    : <span role="status">{zh ? '正在读取图片…' : 'Loading image…'}</span>
}
