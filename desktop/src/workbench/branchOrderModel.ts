import type { BranchOrder, HubDirEntry, HubProjectCanvasMeta } from '../bridge/hub'
import type { FolderPage, OrderRow } from '../bridge/hubFolderPage'

export function sequenceLabel(meta: HubProjectCanvasMeta, page: FolderPage | undefined, entry: HubDirEntry,
  sequence: boolean, index: number) {
  const order = page?.orderRootId && meta.orders?.find(o => o.root.stableId === page.orderRootId)
  if (order ? !order.numbered : !sequence) return ''
  const rank = order ? entry.rank : (page?.offset ?? 0) + index + 1
  return rank ? String(rank).padStart(2, '0') : ''
}

// 预演与 pages.rs::natural_name_key 保持一致，数段按有效长度排序，原始 UTF-8 长度和名称用于打破平局。
const encoder = new TextEncoder()
function nameKey(name: string) {
  const raw = encoder.encode(name)
  const folded = name.toLowerCase().replace(/[0-9]+/g, digits => {
    const significant = digits.replace(/^0+/, '')
    return '0' + String(significant.length).padStart(8, '0') + significant
  })
  return encoder.encode(folded + '\0' + String(raw.length).padStart(8, '0') + name)
}
function compare(a: Uint8Array, b: Uint8Array) {
  for (let i = 0; i < a.length && i < b.length; i++) {
    if (a[i] !== b[i]) return a[i]! - b[i]!
  }
  return a.length - b.length
}

export function autoOrder(rows: OrderRow[], meta: HubProjectCanvasMeta, folderId: string, timeline: boolean) {
  const sortable = rows.map(row => ({
    row, key: nameKey(row.name),
    pinned: !!meta.nodeStyles[folderId + '::' + row.relPath.join('/')]?.pinned,
  }))
  return sortable.sort((a, b) => Number(b.pinned) - Number(a.pinned) ||
    (timeline ? (b.row.modifiedAt ?? -1) - (a.row.modifiedAt ?? -1) : 0) ||
    Number(a.row.kind === 'file') - Number(b.row.kind === 'file') || compare(a.key, b.key)).map(({row}) => row)
}

export function restoreManual(rows: OrderRow[], previous?: BranchOrder) {
  const byId = new Map(rows.map(row => [row.stableId, row]))
  const result: OrderRow[] = []
  for (const item of previous?.members ?? []) {
    const row = byId.get(item.stableId)
    if (row && item.kind === row.kind) {
      result.push(row)
      byId.delete(row.stableId)
    }
  }
  return result.concat([...byId.values()])
}
