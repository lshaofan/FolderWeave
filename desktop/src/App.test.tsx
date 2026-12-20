// @vitest-environment jsdom
import { afterEach, expect, it } from 'vitest'
import { cleanup, fireEvent, render, screen } from '@testing-library/react'
import { App } from './App'

afterEach(() => {
  cleanup()
  localStorage.clear()
})

const connect = async () => ({ protocol: 1 as const, version: '0.1.0-alpha.1', capabilities: ['sample'] })

it('does not expose the native error and retries a failed connection', async () => {
  let failed = true
  render(<App language="zh" connect={() => failed ? Promise.reject(new Error('/private/path')) : connect()} />)
  expect((await screen.findByRole('alert')).textContent).not.toContain('/private/path')
  failed = false
  fireEvent.click(screen.getByText('重试'))
  expect(await screen.findByText('体验示例')).toBeDefined()
})

it('allows keyboard navigation, isolated sample edits and reset', async () => {
  render(<App language="zh" connect={connect} />)
  const first = await screen.findByText('打开文件夹')
  const button = first.closest('button')!
  button.focus()
  fireEvent.keyDown(button, { key: 'End' })
  expect(document.activeElement?.textContent).toContain('体验示例')
  fireEvent.click(screen.getByText('体验示例'))
  const note = screen.getByRole('textbox') as HTMLTextAreaElement
  const original = note.value
  fireEvent.change(note, { target: { value: '临时编辑' } })
  expect(note.value).toBe('临时编辑')
  fireEvent.click(screen.getByText('重置示例'))
  expect(note.value).toBe(original)
})

it('retains the explicit language after restart', async () => {
  const view = render(<App language="zh" connect={connect} />)
  fireEvent.click(await screen.findByText('English'))
  view.unmount()
  render(<App language="zh" connect={connect} />)
  expect(await screen.findByText('Explore sample')).toBeDefined()
})

it('skips the introduction across launches and can return to it', async () => {
  const view = render(<App language="zh" connect={connect} />)
  fireEvent.click(await screen.findByText('跳过引导'))
  view.unmount()
  render(<App language="zh" connect={connect} />)
  expect(await screen.findByText('工作台')).toBeDefined()
  fireEvent.click(screen.getByText('显示引导'))
  expect(screen.getByText('欢迎使用织档')).toBeDefined()
})

it('keeps unavailable actions inert and does not activate a missing sample', async () => {
  render(<App language="zh" connect={async () => ({ ...await connect(), capabilities: [] })} />)
  fireEvent.click(await screen.findByText('打开文件夹'))
  fireEvent.click(screen.getByText('体验示例'))
  expect(screen.queryByRole('textbox')).toBeNull()
})

it.each(['体验示例', '装修预算'])('restores focus to %s on return', async label => {
  render(<App language="zh" connect={connect} />)
  fireEvent.click(await screen.findByText(label))
  fireEvent.click(screen.getByText('返回'))
  expect(document.activeElement).toBe(screen.getByText(label).closest('button'))
})

it('keeps five examples independent, resets only the current one and forgets edits on restart', async () => {
  const first = render(<App language="zh" connect={connect} />)
  fireEvent.click(await screen.findByText('体验示例'))
  const list = screen.getByRole('combobox', { name:'示例项目' }) as HTMLSelectElement
  expect([...list.options].map(option => option.text)).toEqual(['新居改造','软件开发','毕业论文','客户合同','个人整理'])
  const note = screen.getByRole('textbox') as HTMLTextAreaElement
  const original = note.value
  fireEvent.change(note, { target: { value: '装修草稿' } })
  fireEvent.change(list, { target: { value: '2' } })
  expect(note.value).not.toBe('装修草稿')
  const thesis = note.value
  fireEvent.change(note, { target: { value: '论文草稿' } })
  fireEvent.click(screen.getByText('重置示例'))
  expect(note.value).toBe(thesis)
  fireEvent.change(list, { target: { value: '0' } })
  expect(note.value).toBe('装修草稿')
  first.unmount()
  render(<App language="zh" connect={connect} />)
  fireEvent.click(await screen.findByText('体验示例'))
  expect((screen.getByRole('textbox') as HTMLTextAreaElement).value).toBe(original)
})
