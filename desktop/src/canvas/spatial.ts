import { intersects, type Box } from './layout'

const unit = 640

export function spatialIndex(positions: ReadonlyMap<string, Box>) {
  const buckets = new Map<string, string[]>()
  for (const [id, box] of positions) {
    const x = Math.floor(box.x / unit), y = Math.floor(box.y / unit)
    const key = x + ',' + y
    const bucket = buckets.get(key)
    if (bucket) bucket.push(id)
    else buckets.set(key, [id])
  }

  return (area: Box) => {
    if (positions.size < 64) return [...positions.keys()].filter(id => intersects(area, positions.get(id)!))
    const x0 = Math.floor((area.x - 420) / unit), y0 = Math.floor((area.y - 160) / unit)
    const x1 = Math.floor((area.x + area.w) / unit), y1 = Math.floor((area.y + area.h) / unit)
    if ((x1 - x0 + 1) * (y1 - y0 + 1) > positions.size) {
      return [...positions.keys()].filter(id => intersects(area, positions.get(id)!))
    }
    const visible: string[] = []
    for (let y = y0; y <= y1; y++) for (let x = x0; x <= x1; x++) {
      for (const id of buckets.get(x + ',' + y) ?? []) if (intersects(area, positions.get(id)!)) visible.push(id)
    }
    return visible
  }
}
