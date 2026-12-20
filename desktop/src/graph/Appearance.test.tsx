// @vitest-environment jsdom
import { cleanup, render, screen } from '@testing-library/react'
import { afterEach, expect, it } from 'vitest'
import type { Drawing } from '../bridge/graph'
import { GraphNodeMedia, resolveNodeStyles } from './Appearance'
import { GraphEdges } from './GraphEdges'

afterEach(cleanup)

it('沿实体层级继承，并让单个节点覆盖与复位不影响祖先和其他分支', () => {
  const drawing: Drawing = {
    version: 1, revision: 'r1', canSave: true,
    nodes: [
      { id: 'a', kind: 'topic', state: 'ready', label: '资料', style: { color: '#333333', bold: true, inherit: true } },
      { id: 'b', kind: 'topic', state: 'ready', label: '草稿', style: { color: '#666666' } },
      { id: 'c', kind: 'topic', state: 'ready', label: '定稿' },
      { id: 'd', kind: 'topic', state: 'unavailable', label: null, style: { tag: '前一个来源' } },
    ],
    edges: [
      { id: 'e1', from: 'a', to: 'b', kind: 'hierarchy' },
      { id: 'e2', from: 'a', to: 'c', kind: 'reference' },
      { id: 'e3', from: 'a', to: 'd', kind: 'hierarchy' },
    ],
  }
  const styles = resolveNodeStyles(drawing)
  expect(styles.get('a')).toMatchObject({ color: '#333333', bold: true })
  expect(styles.get('b')).toEqual({ color: '#666666', bold: true })
  expect(styles.get('c')).toBeUndefined()
  expect(styles.get('d')).toBeUndefined()
  const reset = { ...drawing, nodes: drawing.nodes.map(node => node.id === 'b' ? { ...node, style: {} } : node) }
  expect(resolveNodeStyles(reset).get('b')).toEqual({ color: '#333333', bold: true })
})

it('在画布应用隐藏、接点、折线、文字和双向箭头', () => {
  const positions = new Map([
    ['a', {x: 40, y: 60, w: 120, h: 40}],
    ['b', {x: 250, y: 160, w: 200, h: 40}],
  ])
  const { container } = render(<GraphEdges positions={positions} nodes={new Map([['a', { state: 'ready' }], ['b', { state: 'ready' }]])} selected={new Set(['a'])} edges={[
    { id: 'hidden', from: 'a', to: 'b', kind: 'reference', style: { hidden: true } },
    { id: 'shown', from: 'a', to: 'b', kind: 'custom', style: {
      start: 'top', end: 'bottom', direction: 'both', line: 'elbow', label: '审核', width: 3, dash: 'dotted',
    } },
  ]}/>)
  expect(container.querySelector('path[data-kind=reference]')).toBeNull()
  const path = container.querySelector('path[data-kind=custom]')
  expect(path?.getAttribute('d')).toMatch(/^M 100 60 L .* L 350 200$/)
  expect(path?.getAttribute('marker-start')).toMatch(/arrow/)
  expect(path?.getAttribute('marker-end')).toMatch(/arrow/)
  expect(path?.getAttribute('style')).toContain('3')
  expect(screen.getByText('审核')).toBeTruthy()
})

it('来源不可用时隐藏图像与原封面', () => {
  const { container } = render(<GraphNodeMedia node={{
    id: 'a', kind: 'image', state: 'unavailable', label: null, capture: { format: 'png', content: 'YWJj' },
  }} style={{ cover: '#223344', thumbnail: true }}/>)
  expect(container.childElementCount).toBe(0)
})

it('端点失联后保留关系线，剔除 SVG 中之前授权的关系文字', () => {
  const positions = new Map([
    ['a', { x: 0, y: 0, w: 100, h: 40 }],
    ['b', { x: 150, y: 0, w: 100, h: 40 }],
  ])
  const props = { positions, selected: new Set<string>(), edges: [{
    id: 'e1', from: 'a', to: 'b', kind: 'custom' as const, style: { color: '#334455', label: '曾授权关系' },
  }] }
  const view = render(<GraphEdges {...props} nodes={new Map([['a', { state: 'ready' }], ['b', { state: 'ready' }]])}/>)
  expect(screen.getByText('曾授权关系')).toBeTruthy()
  view.rerender(<GraphEdges {...props} nodes={new Map([['a', { state: 'ready' }], ['b', { state: 'unavailable' }]])}/>)
  expect(screen.queryByText('曾授权关系')).toBeNull()
  expect(view.container.querySelector('path[data-kind=custom]')?.getAttribute('style')).toContain('#334455')
})
