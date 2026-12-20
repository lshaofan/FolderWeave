import { expect, it } from 'vitest'
import { projectCanvas, revealCanvasItem, emptyDisclosure, type CanvasSource } from './projection'

it('十万项的目录可逐批访问，局部搜索对象能直接展开到所在批次', () => {
  const ids = Array.from({ length: 100_000 }, (_, index) => 'n' + index)
  const source: CanvasSource = {
    get: id => ({ id, label: id, parent: id === 'root' ? undefined : 'root', w: 200, h: 40 }),
    children: id => id === undefined ? ['root'] : id === 'root' ? ids : [],
  }
  const first = projectCanvas(source, 'root', 'none', emptyDisclosure, () => false)
  expect(first.items).toHaveLength(50)
  expect(first.items.find(item => item.synthetic?.kind === 'page')?.synthetic).toMatchObject({ count: 99_952, step: 1 })
  const next = projectCanvas(source, 'root', 'none', { ...emptyDisclosure, pages: new Map([['root', 1]]) }, () => false)
  expect(next.items.some(item => item.id === 'n48')).toBe(true)
  expect(next.items.some(item => item.id === 'n1')).toBe(false)
  const revealed = revealCanvasItem(source, 'root', 'none', emptyDisclosure, 'n99999')
  const last = projectCanvas(source, 'root', 'none', revealed, () => false)
  expect(last.items.some(item => item.id === 'n99999')).toBe(true)
  expect(last.items.some(item => item.synthetic?.kind === 'page' && item.synthetic.step > 0)).toBe(false)
})

it('折叠的聚合项可独立展开，搜索从同一聚合项定位命中', () => {
  const files = ['document', 'image', 'pdf']
  const source: CanvasSource = {
    get: id => ({ id, label: id, parent: id === 'root' ? undefined : 'root', w: 200, h: 36 }),
    children: id => id === 'root' ? files : [],
    group: id => id === 'image' ? '图像' : '文档',
  }
  const collapsed = projectCanvas(source, 'root', 'type', emptyDisclosure, () => false)
  expect(collapsed.items.map(item => item.label)).toEqual(['root', '文档', '图像'])
  expect(collapsed.items[1]?.synthetic).toMatchObject({ kind: 'group', count: 2, expanded: false })
  const revealed = revealCanvasItem(source, 'root', 'type', emptyDisclosure, 'pdf')
  const expanded = projectCanvas(source, 'root', 'type', revealed, () => false)
  expect(expanded.items.map(item => item.label)).toEqual(['root', '文档', 'document', 'pdf', '图像'])
  expect(expanded.items.find(item => item.id === 'pdf')?.parent).toBe(expanded.items[1]?.id)
})
