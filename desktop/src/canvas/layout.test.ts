import { describe, expect, it } from 'vitest'
import { layoutCanvas, layoutModes, type CanvasItem } from './layout'

const nodes: CanvasItem[] = [
  { id: 'root', label: '根', w: 200, h: 44 },
  { id: 'one', label: '早', parent: 'root', w: 200, h: 44, date: 1 },
  { id: 'two', label: '晚', parent: 'root', w: 210, h: 44, date: 10 },
]

describe('画布布局', () => {
  it('切换六种布局时保留锁定节点，独立保存该布局的手动位置', () => {
    const pinned = new Map([['one', { x: -320, y: 175 }]])
    const manual = new Map([['two', { x: 640, y: 512 }]])
    expect(layoutModes).toHaveLength(6)
    for (const mode of layoutModes) {
      const positions = layoutCanvas(nodes, mode, pinned, mode === 'free' ? manual : new Map())
      expect(positions.get('one')).toMatchObject({ x: -320, y: 175 })
      if (mode === 'free') expect(positions.get('two')).toMatchObject({ x: 640, y: 512 })
      else expect(positions.get('two')).not.toMatchObject({ x: 640, y: 512 })
    }
    const horizontal = layoutCanvas(nodes, 'horizontal', new Map(), new Map())
    const vertical = layoutCanvas(nodes, 'vertical', new Map(), new Map())
    expect(horizontal.get('one')!.x).toBeGreaterThan(horizontal.get('root')!.x)
    expect(vertical.get('one')!.y).toBeGreaterThan(vertical.get('root')!.y)
    expect(layoutCanvas(nodes, 'mindMap', new Map(), new Map()).get('two')!.x).toBeLessThan(0)
  })
})
