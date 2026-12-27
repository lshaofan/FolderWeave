import type { HubLibraryItem, HubState, KnowledgeBlock } from '../../bridge/hub'
import type { StandardTarget } from '../../bridge/standards'
import { versionLabels } from '../versions/useVisibleVersions'

export const standardRejections = new Map<string, [string, string]>([
  ['STANDARDS_LIMIT', ['规范目录最多 500 条，文件不超过 1 MiB。', 'Use up to 500 entries in a file no larger than 1 MiB.']],
  ['REPLACEMENT_CYCLE', ['替代关系不能形成循环，请检查后续规范。', 'The replacements form a cycle. Check successor links.']],
  ['STANDARD_IN_USE', ['该资料仍有替代关系或引用，请先核对影响。', 'Check linked replacements and references before removal.']],
])
export function standardMessage(code: string, zh: boolean) {
  const mapped = standardRejections.get(code)
  if (mapped) return mapped[zh ? 0 : 1]
  switch (code) {
    case 'INVALID_INPUT': return zh ? '请检查规范编号、日期顺序和替代关系。' : 'Check codes, date order and successor links.'
    case 'BAD_FILE': return zh ? '请选择 UTF-8 编码的 JSON 规范目录。' : 'Choose a UTF-8 JSON catalog.'
    case 'AMBIGUOUS': return zh ? '规范编号有重名，请先消除歧义。' : 'Resolve duplicate standard codes first.'
    case 'NOT_FOUND': return zh ? '未找到关联对象，请重新核对。' : 'A linked item was not found. Review the references.'
    case 'STALE_REVISION': case 'STALE_SESSION': case 'OPERATION_CONFLICT':
      return zh ? '工作台已变化，请刷新后重新核对。' : 'The workspace changed. Refresh and review again.'
    default: return zh ? '无法核实结果，请重新核对。' : 'Could not verify the result. Check again.'
  }
}
export const statuses = {
  unverified: ['未核验', 'Unverified'], effective: ['现行有效', 'Effective'], superseded: ['已被替代', 'Superseded'],
  upcoming: ['待实施', 'Upcoming'], obsolete: ['已废止', 'Obsolete'],
} as const
export const standardLabels = (items: HubLibraryItem[]) =>
  versionLabels(items.map(item => ({ id: item.id, name: [item.code, item.title].filter(Boolean).join(' · ') })))

export function visibleTargets(state: HubState, itemId: string, targets: StandardTarget[], zh: boolean) {
  const projects = versionLabels(state.projects)
  const pages = state.knowledgePages.filter(page => page.trashedAt === null)
  const names = versionLabels(pages.map(p => ({ id: p.id, name: p.title })))
  const pageById = new Map(pages.map(p => [p.id, p]))
  const blocks = new Map<string, Map<string, string>>()
  const labels = new Map<string, { target: StandardTarget; label: string }>()
  for (const target of targets) {
    if (target.kind === 'project') {
      const name = projects.get(target.projectId)
      if (name) labels.set(JSON.stringify(['p', target.projectId]), { target, label: (zh ? '项目 · ' : 'Project · ') + name })
      continue
    }
    const { pageId, blockId } = target
    const page = pageById.get(pageId)
    if (!page?.references?.some(ref => ref.kind === 'library' && ref.blockId === blockId &&
      ref.targetId === itemId && ref.available !== false)) continue
    if (!blocks.has(pageId)) {
      const rows = new Map<string, string>()
      const walk = (list: KnowledgeBlock[]) => {
        for (const b of list) {
          const text = b.text.trim().slice(0, 70)
          rows.set(b.id, '#' + (rows.size + 1) + (text ? ' · ' + text : ''))
          if (b.children?.length) walk(b.children)
        }
      }
      walk(page.blocks ?? [])
      blocks.set(pageId, rows)
    }
    const block = blocks.get(pageId)?.get(blockId)
    if (block) labels.set(JSON.stringify(['k', pageId, blockId]), {
      target, label: [zh ? '知识页' : 'Knowledge', names.get(pageId), block].join(' · '),
    })
  }
  return labels
}
