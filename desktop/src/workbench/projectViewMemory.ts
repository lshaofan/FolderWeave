export type ProjectViewMode = 'canvas' | 'list' | 'thumbnails' | 'detail'
export type ViewMemory = {
  mode?: ProjectViewMode
  outline?: boolean
  collapsed?: string[]
  camera?: { x: number; y: number; zoom: number }
  target?: { folderId: string; stableId: string; kind: 'file' | 'folder'; browse?: boolean }
}

const validId = (value: unknown): value is string => typeof value === 'string' && value.length > 0 &&
  value.length <= 512 && !/[\\/\0]/.test(value)
const coordinate = (n: number) => Number.isFinite(n) && Math.abs(n) <= 1e8

// 仅持久化布局数值、根 ID 和经宿主核实的记录 ID。旧数据、损坏数据和禁用存储均回退到默认布局。
export function projectViewMemory(spaceId: string, projectId: string, readOnly: boolean) {
  const key = 'folderweave:project-view:v1:' + JSON.stringify([spaceId, projectId])
  const read = (): ViewMemory => {
    const result: ViewMemory = {}
    try {
      const data = JSON.parse(localStorage.getItem(key) ?? 'null')
      if (!data) return result
      if (['canvas', 'list', 'thumbnails', 'detail'].includes(data.mode)) result.mode = data.mode
      if (typeof data.outline === 'boolean') result.outline = data.outline
      if (Array.isArray(data.collapsed)) result.collapsed = data.collapsed.filter(validId).slice(0, 200)
      const camera = data.camera
      if (camera && coordinate(camera.x) && coordinate(camera.y) && typeof camera.zoom === 'number' &&
          camera.zoom > 0 && camera.zoom <= 1.6) result.camera = { x: camera.x, y: camera.y, zoom: camera.zoom }
      const target = data.target
      if (target && validId(target.folderId) && validId(target.stableId) && ['file', 'folder'].includes(target.kind)) {
        result.target = { folderId: target.folderId, stableId: target.stableId, kind: target.kind,
          browse: target.kind === 'folder' && target.browse === true }
      }
    } catch { /* 系统可能不允许读取本机偏好。 */ }
    return result
  }
  const update = (change: Partial<ViewMemory>) => {
    if (readOnly) return
    try {
      localStorage.setItem(key, JSON.stringify({ ...read(), ...change }))
    } catch { /* 偏好写入失败不影响当前操作。 */ }
  }
  return {
    read, update,
    camera: (pan: { x: number; y: number }, zoom: number) => update({ camera: { x: pan.x, y: pan.y, zoom } }),
    root: (id: string, open: boolean) => {
      const collapsed = new Set(read().collapsed)
      if (open) collapsed.delete(id)
      else collapsed.add(id)
      update({ collapsed: [...collapsed] })
    },
  }
}
