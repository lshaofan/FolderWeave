import { useEffect, useState } from 'react'
import type { KnowledgeBlock } from '../../bridge/hub'
import { readKnowledgeAttachment, type KnowledgeAsset } from '../../bridge/hubKnowledge'
import { readCaptureImage } from '../CanvasCards'
import { block } from './blocks'

export const allowedMedia = {
  image: 'image/jpeg,image/png',
  audio: 'audio/mpeg,audio/mp4,audio/wav,audio/ogg,audio/webm',
  video: 'video/mp4,video/webm,video/quicktime',
  attachment: '',
}
export type Media = keyof typeof allowedMedia
export async function prepareFile(file: File, kind: Media) {
  if (!file.size || file.size > 6 * 1024 * 1024) throw Error()
  const image = ['image/jpeg', 'image/png'].includes(file.type)
  if (kind !== 'attachment' && !allowedMedia[kind].split(',').includes(file.type)) throw Error()
  if (new TextEncoder().encode(file.name).length > 160 || /[:/\\]/.test(file.name)) throw Error()
  const dataBase64 = image
    ? (await readCaptureImage(file)).content
    : await new Promise<string>((resolve, reject) => {
        const reader = new FileReader()
        reader.onload = () => resolve(String(reader.result).split(',')[1] ?? '')
        reader.onerror = reject
        reader.readAsDataURL(file)
      })
  if (!dataBase64) throw Error()
  const b = {
    ...block(image ? 'image' : kind),
    attachmentName: file.name,
    attachmentMime: file.type || 'application/octet-stream',
  }
  return { b, upload: { blockId: b.id, dataBase64 } }
}

type Props = {
  session: string
  spaceId: string
  pageId: string
  expectedRevision: number
  block: KnowledgeBlock
  versionId?: string
  dataBase64?: string
  zh: boolean
}
export function Attachment({
  session,
  spaceId,
  pageId,
  expectedRevision,
  block: b,
  versionId,
  dataBase64,
  zh,
}: Props) {
  const [asset, setAsset] = useState<KnowledgeAsset>()
  const [failed, setFailed] = useState(!dataBase64 && !b.attachmentPath)
  const [load, setLoad] = useState(b.type !== 'attachment')
  useEffect(() => {
    let active = true
    if (!dataBase64 && load && b.attachmentPath)
      void readKnowledgeAttachment(session, {
        spaceId,
        pageId,
        expectedRevision,
        blockId: b.id,
        expectedAttachmentPath: b.attachmentPath,
        versionId,
      })
        .then((value) => {
          if (value.name !== b.attachmentName || value.mime !== (b.attachmentMime ?? 'application/octet-stream'))
            throw Error()
          if (active) setAsset(value)
        })
        .catch(() => {
          if (active) setFailed(true)
        })
    return () => {
      active = false
    }
  }, [
    load,
    session,
    spaceId,
    pageId,
    expectedRevision,
    b.id,
    b.attachmentPath,
    b.attachmentName,
    b.attachmentMime,
    versionId,
    dataBase64,
  ])
  const bytes = dataBase64 ?? asset?.dataBase64
  const image = b.type === 'image' && ['image/png', 'image/jpeg'].includes(b.attachmentMime ?? '')
  const download = () => {
    if (!bytes) return
    try {
      const binary = Uint8Array.from(atob(bytes), (c) => c.charCodeAt(0))
      const a = document.createElement('a')
      a.href = URL.createObjectURL(new Blob([binary], { type: 'application/octet-stream' }))
      a.download = b.attachmentName ?? 'attachment'
      a.click()
      setTimeout(() => URL.revokeObjectURL(a.href), 1000)
    } catch {
      setFailed(true)
    }
  }
  return (
    <div className="kb-attachment">
      {image && bytes && !failed && (
        <img
          alt={b.attachmentName}
          src={'data:' + b.attachmentMime + ';base64,' + bytes}
          onError={() => setFailed(true)}
        />
      )}
      {bytes && b.type === 'audio' && allowedMedia.audio.split(',').includes(b.attachmentMime ?? '') && (
        <audio controls preload="metadata" src={'data:' + b.attachmentMime + ';base64,' + bytes} />
      )}
      {bytes && b.type === 'video' && allowedMedia.video.split(',').includes(b.attachmentMime ?? '') && (
        <video controls preload="metadata" src={'data:' + b.attachmentMime + ';base64,' + bytes} />
      )}
      {failed ? (
        <span role="alert">
          {zh ? '附件暂不可用' : 'Attachment unavailable'} · {b.attachmentName}
        </span>
      ) : (
        <button className="hub-btn" disabled={load && !bytes} onClick={() => (bytes ? download() : setLoad(true))}>
          {bytes
            ? zh
              ? '另存附件'
              : 'Save attachment'
            : load
              ? zh
                ? '读取中'
                : 'Loading'
              : zh
                ? '读取附件'
                : 'Load attachment'}{' '}
          · {b.attachmentName}
        </button>
      )}
    </div>
  )
}
