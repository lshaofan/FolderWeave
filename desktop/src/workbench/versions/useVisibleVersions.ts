import { useMemo } from 'react'
import type { HubProject } from '../../bridge/hub'
import type { ProjectVersionsView } from '../../bridge/hubVersions'
import type { VisibleFile } from './ProjectVersions'

// 序号按来源顺序确定，过滤不可用目录或按引用顺序展示时不得重新编号。
export function versionLabels(records: { id: string; name: string }[]) {
  const names = new Map(records.map(({ id, name }) => [id, name]))
  const counts = new Map<string, number>()
  for (const name of names.values()) counts.set(name, (counts.get(name) ?? 0) + 1)
  // 预留全部原名，例如“工程 #1”不能与“工程”的自动序号重名。
  const taken = new Set(names.values())
  const next = new Map<string, number>()
  return new Map(
    [...names].map(([id, name], index) => {
      if (counts.get(name) === 1) return [id, name]
      let number = Math.max(index + 1, next.get(name) ?? 1)
      while (taken.has(name + ' #' + number)) number++
      next.set(name, number + 1)
      const label = name + ' #' + number
      taken.add(label)
      return [id, label]
    }),
  )
}

export function useVisibleVersions(project: HubProject, view?: ProjectVersionsView) {
  // 版本扫描按偏好过滤，另排除画布单独隐藏的根、祖先、文件与扩展名。
  const styles = project.canvasMeta?.nodeStyles
  return useMemo(() => {
    const hiddenExts = new Set(project.canvasMeta?.hiddenExts.map((ext) => ext.toLowerCase()))
    const visible = new Map<string, VisibleFile>()
    const roots = versionLabels(project.folders)
    for (const folder of project.folders) {
      if (
        folder.status !== 'available' ||
        styles?.[folder.id + '::']?.hidden ||
        view?.unavailable.some((f) => f.folderId === folder.id)
      )
        roots.delete(folder.id)
    }
    for (const file of view?.files ?? []) {
      if (styles?.['target:' + file.stableId]?.hidden) continue
      const leaf = file.relPath.at(-1)!
      if (leaf.lastIndexOf('.') > 0 && hiddenExts.has(leaf.slice(leaf.lastIndexOf('.') + 1).toLowerCase())) continue
      if (
        styles &&
        file.relPath.some((_, i) => styles[file.folderId + '::' + file.relPath.slice(0, i + 1).join('/')]?.hidden)
      )
        continue
      const root = roots.get(file.folderId)
      if (root)
        visible.set(file.stableId, {
          ...file,
          label: [root, ...file.relPath].join(' / '),
          directory: [root, ...file.relPath.slice(0, -1)].join(' / '),
        })
    }
    return visible
  }, [view, project.folders, project.canvasMeta, styles])
}
