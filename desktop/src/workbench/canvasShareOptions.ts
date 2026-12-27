import type { HubCanvasFreeCard, HubProjectCanvasMeta } from '../bridge/hub'
import type { CanvasShareScope } from '../bridge/hubCanvasShare'

export type ShareDirectory = { id: string; folderId: string }

// 这里只采集画布位置。分享页面的名称来自宿主核验后的公开投影。
export function canvasShareOptions(meta: HubProjectCanvasMeta, cards: HubCanvasFreeCard[], directories: ShareDirectory[]) {
  const topicIds = new Set(meta.topics.map(topic => topic.id))
  const aliases = new Map(meta.freeCards.filter(card => card.kind === 'topic' && topicIds.has(card.id))
    .map(card => ['card:' + card.id, 'topic:' + card.id]))
  const choices = new Set([
    ...meta.topics.map(topic => 'topic:' + topic.id),
    ...cards.map(card => aliases.get('card:' + card.id) ?? 'card:' + card.id),
    ...directories.map(directory => directory.id),
  ])
  return { choices: [...choices], aliases }
}

function directoryLocation(key: string) {
  const separator = key.indexOf('::')
  if (separator <= 0) return undefined
  const folderId = key.slice(0, separator)
  if (/[:/\\]/.test(folderId)) return undefined
  const path = key.slice(separator + 2)
  return { folderId, parts: path ? path.split('/') : [] }
}

export function visibleKeysForShare(scope: CanvasShareScope, keys: string[], visibleKeys: string[]) {
  if (scope === 'all') return visibleKeys

  const ancestors = new Set<string>()
  for (const key of keys) {
    const location = directoryLocation(key)
    if (!location) continue
    const { folderId, parts } = location
    let ancestor = folderId + '::'
    ancestors.add(ancestor)
    for (const [index, part] of parts.entries()) {
      ancestor += (index === 0 ? '' : '/') + part
      ancestors.add(ancestor)
    }
  }
  const branch = scope === 'branch' && keys[0] ? directoryLocation(keys[0]) : undefined
  return visibleKeys.filter(key => {
    if (ancestors.has(key)) return true
    if (!branch) return false
    const location = directoryLocation(key)
    return location?.folderId === branch.folderId && branch.parts.every((part, index) => location.parts[index] === part)
  })
}
