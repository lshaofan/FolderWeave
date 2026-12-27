import { useEffect, useState } from 'react'
import { hubProjectFilePreview, hubTargetResolve } from '../bridge/hub'
import type { SearchHit } from '../bridge/hubSearch'
import { previewProof } from './usePreviewChanges'

export function SearchFileRead({ session, spaceId, revision, hit, zh }: {
  session: string; spaceId: string; revision: number; hit: SearchHit; zh: boolean
}) {
  const [content, setContent] = useState<string>()
  const [failed, setFailed] = useState(false)
  useEffect(() => {
    let live = true
    const read = async () => {
      const { projectId, folderId, id, catalogRevision } = hit
      if (!projectId || !folderId || !catalogRevision) throw Error()
      const target = await hubTargetResolve(session, { spaceId, projectId, folderId, kind: 'file',
        expectedRevision: revision, selector: { by: 'record', stableId: id } })
      if (!live) return
      if (target.catalogRevision !== catalogRevision || target.stableId !== id) throw Error()
      const file = await hubProjectFilePreview(session, projectId, folderId, target.relPath, previewProof(target))
      if (!live) return
      if (file.folderId !== folderId || JSON.stringify(file.relPath) !== JSON.stringify(target.relPath)) throw Error()
      const body = file.text || file.rows?.slice(0, 20).map(row => row.join(' · ')).join('\n') || file.summary
      setContent(body ? body.slice(0, 4000) : (zh ? '请定位到画布查看此格式。' : 'View this format on the canvas.'))
    }
    const clear = () => { live = false; setContent(undefined); setFailed(true) }
    const changed = (event: Event) => {
      const detail = (event as CustomEvent).detail
      if (detail?.spaceId === spaceId && detail.projectId === hit.projectId && detail.folderId === hit.folderId) clear()
    }
    window.addEventListener('folderweave-hub-file-changed', changed)
    window.addEventListener('blur', clear)
    void read().catch(() => { if (live) clear() })
    return () => { live = false; window.removeEventListener('blur', clear); window.removeEventListener('folderweave-hub-file-changed', changed) }
  }, [session, spaceId, revision, hit, zh])
  return <p role="status" style={{whiteSpace:'pre-wrap', overflowWrap:'anywhere'}}>
    {failed ? (zh ? '文件不可用，请刷新结果。' : 'File unavailable. Refresh results.')
      : content ?? (zh ? '正在核实文件…' : 'Checking file…')}
  </p>
}
