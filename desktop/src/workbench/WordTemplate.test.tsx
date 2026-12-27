// @vitest-environment jsdom
import { act, render, cleanup, fireEvent, screen, waitFor } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import type { HubState } from '../bridge/hub'
import { HubShell } from './HubShell'
import { change, click, fixture, send } from './canvasFixture'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
afterEach(() => {
  cleanup()
  send.mockReset()
  vi.restoreAllMocks()
})
const preview = 'hub_word_template_preview'
const save = 'hub_word_template_export'
const calls = (op: string) => send.mock.calls.filter(([cmd]) => cmd === op).map(([, args]) => args)
function choose(name = '情况说明.docx', file = new File(['<docx>'], name)) {
  fireEvent.change(screen.getByLabelText('选择 DOCX 模板'), { target: { files: [file] } })
}
function setup(mode: 'organize' | 'readOnly' = 'organize', language: 'zh' | 'en' = 'zh') {
  fixture()
  const prior = send.getMockImplementation()!
  const controls = {
    hiddenCode: false,
    collision: false,
    error: '',
    hold: undefined as Promise<void> | undefined,
    revision: 1,
  }
  send.mockImplementation(async (cmd, args) => {
    if (cmd === 'hub_state_read') {
      const state = structuredClone(await prior(cmd, args)) as HubState
      state.revision = controls.revision
      const p = state.projects[0]!
      p.code = 'A-01'
      state.projects.push({ ...p, id: 'other', code: 'A-02', folders: [] })
      if (controls.hiddenCode) state.prefs.fieldLabels.code = { label: '项目编号', visibility: 'hidden' }
      if (controls.collision) {
        state.projects.push(
          { ...p, id: 'a', name: '甲', code: 'A' },
          { ...p, id: 'b', name: '甲 · A', code: '' },
          { ...p, id: 'c', name: '甲 · A #3', code: '' },
        )
      }
      return state
    }
    if (cmd === preview) {
      const { query } = args as { query: { mappings?: Record<string, string>; includeSensitive?: boolean } }
      const hit = query.mappings?.['project.client'] === 'department'
      const field = (
        key: string,
        field: string | null,
        value: string | null,
        status: string,
        count = 1,
        sensitive = false,
      ) => ({ key, field, value, status, count, sensitive })
      const result = {
        previewId: 'proof-' + calls(preview).length,
        suggestedName: '情况说明（新）.docx',
        warnings: ['TEMPLATE_CONTENT_UNCHECKED'],
        fields: [
          query.mappings?.['project.name'] === ''
            ? field('project.name', null, null, 'unknown', 4)
            : field('project.name', 'name', '档案项目', 'filled', 4),
          field(
            'project.client',
            hit ? 'department' : null,
            hit && query.includeSensitive ? '甲 & 乙 <联合>' : null,
            hit ? (query.includeSensitive ? 'filled' : 'sensitive') : 'unknown',
            1,
            hit,
          ),
          ...(controls.hiddenCode
            ? [
                field(
                  'project.code',
                  'code',
                  query.includeSensitive ? 'A-02' : null,
                  query.includeSensitive ? 'filled' : 'sensitive',
                  1,
                  true,
                ),
              ]
            : []),
          field('开始', 'startDate', null, 'missing'),
          field(
            '内部',
            'notes',
            query.includeSensitive ? '仅供核对的内部批注' : null,
            query.includeSensitive ? 'filled' : 'sensitive',
            1,
            true,
          ),
        ],
      }
      await controls.hold
      if (controls.error) throw { code: controls.error, message: '/Users/private/secret' }
      return result
    }
    if (cmd === save) {
      if (controls.error) throw { code: controls.error, message: '/Users/private/secret' }
      return { saved: true, fileName: '另存件.docx' }
    }
    return prior(cmd, args)
  })
  return {
    controls,
    async open() {
      render(
        <HubShell
          host={{ version: '0.1.0', protocol: 1, capabilities: ['hub'] }}
          workspace={{ session: 'session', activeId: 's', mode, spaces: [{ id: 's', name: 's' }] }}
          language={language}
          restoreFocus={false}
          themePrefs={{
            activeTheme: 'su_bai',
            followSystem: false,
            density: 'comfortable',
            highContrast: false,
            reducedMotion: false,
            installedThemeName: null,
          }}
          onThemeChange={vi.fn()}
          onWorkspaceChange={vi.fn()}
          onToggleLanguage={vi.fn()}
          onExpired={vi.fn()}
          onOpenFolderPage={vi.fn()}
          onOpenLegacySuite={vi.fn()}
          onOpenSpaceFile={vi.fn()}
        />,
      )
      await screen.findAllByTitle('档案项目')
      fireEvent.click(screen.getAllByRole('button', { name: language === 'zh' ? /^项目/ : /^Projects/ })[0]!)
      click(language === 'zh' ? 'Word 模板' : 'Word template')
      change(language === 'zh' ? '选择项目' : 'Select project', 'other')
    },
  }
}
const exportButton = () => screen.getByRole('button', { name: '另存为 Word 文档' }) as HTMLButtonElement
const previewButton = () => screen.getByRole('button', { name: '预览填充' }) as HTMLButtonElement
it('项目页选同名项目与本地模板，未知和敏感字段保留，重新预览后只能另存当前版本', async () => {
  const { open } = setup()
  await open()
  choose()
  click('预览填充')
  const client = await screen.findByLabelText('映射 {{project.client}}')
  expect((client as HTMLSelectElement).value).toBe('')
  expect(screen.getByText('4 处')).toBeTruthy()
  expect(screen.getByText('未填写')).toBeTruthy()
  expect(screen.queryByText('仅供核对的内部批注')).toBeNull()
  expect(calls(preview)[0]).toMatchObject({
    version: 1,
    session: 'session',
    query: {
      projectId: 'other',
      templateBase64: btoa('<docx>'),
      spaceId: 's',
      expectedRevision: 1,
      includeSensitive: false,
    },
  })
  expect(calls(save)).toHaveLength(0)
  change('映射 {{project.client}}', 'department')
  expect(exportButton().disabled).toBe(true)
  fireEvent.click(screen.getByLabelText('允许填入敏感字段'))
  click('预览填充')
  expect(await screen.findByText('甲 & 乙 <联合>')).toBeTruthy()
  expect(screen.getByText('仅供核对的内部批注')).toBeTruthy()
  expect(calls(preview)[1]).toMatchObject({
    query: { mappings: { 'project.client': 'department' }, includeSensitive: true },
  })
  fireEvent.click(screen.getByLabelText('允许填入敏感字段'))
  expect(screen.queryByText('仅供核对的内部批注')).toBeNull()
  expect(exportButton().disabled).toBe(true)
  click('预览填充')
  await waitFor(() => expect(exportButton().disabled).toBe(false))
  click('另存为 Word 文档')
  expect(await screen.findByText(/另存件.docx/)).toBeTruthy()
  expect(calls(save)).toEqual([
    {
      version: 1,
      session: 'session',
      input: { previewId: 'proof-3' },
      guard: { spaceId: 's', expectedRevision: 1, operationId: expect.any(String) },
    },
  ])
})
it('非 DOCX、空内容、超过 8 MiB 及宏模板均不保留上次的另存入口', async () => {
  const { open, controls } = setup()
  await open()
  choose()
  click('预览填充')
  await screen.findByLabelText('映射 {{project.client}}')
  for (const file of [
    new File(['a'], 'a.docm'),
    new File([], '空.docx'),
    new File([new Uint8Array(8388609)], '超大.docx'),
  ]) {
    choose(file.name, file)
    expect(previewButton().disabled).toBe(true)
    expect(screen.queryByLabelText('映射 {{project.client}}')).toBeNull()
  }
  expect(calls(preview)).toHaveLength(1)
  controls.error = 'UNSAFE_TEMPLATE'
  choose('宏.docx')
  click('预览填充')
  expect(await screen.findByText(/宏或/)).toBeTruthy()
  expect(document.body.textContent).not.toContain('/Users/private/')
  expect(calls(save)).toHaveLength(0)
})
it('另存取消或重名可改目标，复用已核对的预览，每次点击独立操作', async () => {
  const { open, controls } = setup()
  await open()
  choose()
  click('预览填充')
  await screen.findByLabelText('映射 {{project.client}}')
  for (const [code, message] of [
    ['CANCELLED', /已取消/],
    ['TARGET_EXISTS', /已存在/],
  ] as const) {
    controls.error = code
    click('另存为 Word 文档')
    await screen.findByText(message)
    expect(exportButton().disabled).toBe(false)
  }
  controls.error = ''
  click('另存为 Word 文档')
  await screen.findByText(/另存件.docx/)
  expect(calls(preview)).toHaveLength(1)
  expect(
    new Set(calls(save).map((args) => (args as { guard: { operationId: string } }).guard.operationId)).size,
  ).toBe(3)
})

it('切换同名项目会撤下待返回的敏感预览及用户映射', async () => {
  const { open, controls } = setup()
  await open()
  choose()
  click('预览填充')
  await screen.findByLabelText('映射 {{project.client}}')
  change('映射 {{project.client}}', 'department')
  fireEvent.click(screen.getByLabelText('允许填入敏感字段'))
  let resume!: () => void
  controls.hold = new Promise<void>((resolve) => {
    resume = resolve
  })
  click('预览填充')
  await waitFor(() => expect(calls(preview)).toHaveLength(2))
  change('选择项目', 'p')
  await act(async () => {
    resume()
    await controls.hold
  })
  expect(screen.queryByText('仅供核对的内部批注')).toBeNull()
  expect(screen.queryByLabelText('映射 {{project.client}}')).toBeNull()
  expect((screen.getByLabelText('允许填入敏感字段') as HTMLInputElement).checked).toBe(false)
  click('预览填充')
  await screen.findByLabelText('映射 {{project.client}}')
  expect(calls(preview)[2]).toMatchObject({ query: { projectId: 'p', mappings: {}, includeSensitive: false } })
})
it('修订变化撤下旧预览、映射、敏感选项与另存凭据', async () => {
  const { open, controls } = setup()
  await open()
  choose()
  fireEvent.click(screen.getByLabelText('允许填入敏感字段'))
  click('预览填充')
  await screen.findByText('仅供核对的内部批注')
  controls.revision = 2
  await act(async () => {
    window.dispatchEvent(new Event('folderweave-hub-public-changed'))
  })
  await waitFor(() => expect(screen.queryByText('仅供核对的内部批注')).toBeNull())
  expect(screen.queryByRole('button', { name: '另存为 Word 文档' })).toBeNull()
  expect(calls(save)).toHaveLength(0)
})
it('另存结果不明时只提示核对目标，不自动再写或透露错误原文', async () => {
  const { open, controls } = setup()
  await open()
  choose()
  click('预览填充')
  await screen.findByLabelText('映射 {{project.client}}')
  controls.error = 'TEMPLATE_EXPORT_INCOMPLETE'
  click('另存为 Word 文档')
  await screen.findByText(/结果未能确认/)
  expect(document.body.textContent).not.toContain('/Users/private/')
  expect(screen.queryByRole('button', { name: '另存为 Word 文档' })).toBeNull()
  expect(calls(save)).toHaveLength(1)
})
it('只读模式允许预览而不发出导出命令', async () => {
  const { open } = setup('readOnly')
  await open()
  choose()
  click('预览填充')
  await screen.findByLabelText('映射 {{project.client}}')
  expect(exportButton().disabled).toBe(true)
  expect(calls(save)).toHaveLength(0)
})
it('换模板后清除敏感授权、旧值和映射，手动保留原文必须再次核对', async () => {
  const { open } = setup()
  await open()
  choose()
  click('预览填充')
  await screen.findByLabelText('映射 {{project.client}}')
  change('映射 {{project.client}}', 'department')
  fireEvent.click(screen.getByLabelText('允许填入敏感字段'))
  click('预览填充')
  await screen.findByText('甲 & 乙 <联合>')
  choose('第二份.DOCX')
  expect(screen.queryByText('甲 & 乙 <联合>')).toBeNull()
  expect(screen.queryByText('仅供核对的内部批注')).toBeNull()
  expect((screen.getByLabelText('允许填入敏感字段') as HTMLInputElement).checked).toBe(false)
  click('预览填充')
  await screen.findByLabelText('映射 {{project.client}}')
  expect(calls(preview)[2]).toMatchObject({ query: { mappings: {}, includeSensitive: false } })
  change('映射 {{project.name}}', '')
  expect(exportButton().disabled).toBe(true)
  click('预览填充')
  await waitFor(() => expect(calls(preview)[3]).toMatchObject({ query: { mappings: { 'project.name': '' } } }))
  expect(await screen.findByText(/没有可填入的值/)).toBeTruthy()
  expect(exportButton().disabled).toBe(true)
})
it('长模板名及英文错误可辨，重名时提示与再次另存按钮相邻', async () => {
  const { open, controls } = setup('organize', 'en')
  await open()
  const name = 'VeryLong'.repeat(25) + '.docx'
  fireEvent.change(screen.getByLabelText('Choose DOCX template'), {
    target: { files: [new File(['data'], name)] },
  })
  expect(screen.getByTitle(name)).toBeTruthy()
  click('Preview fields')
  await screen.findByLabelText('Map {{project.name}}')
  controls.error = 'TARGET_EXISTS'
  click('Save Word document as')
  const error = await screen.findByText(/already exists/)
  expect(error.closest('.word-review')?.querySelector('button')).toBeTruthy()
  expect(screen.queryByText(/已存在/)).toBeNull()
})
it('回执不符合手动映射时不能把自动匹配结果当作已确认内容另存', async () => {
  const { open } = setup()
  await open()
  choose()
  click('预览填充')
  await screen.findByLabelText('映射 {{project.client}}')
  change('映射 {{project.client}}', 'code')
  click('预览填充')
  await screen.findByText(/无法核实填充内容/)
  expect(screen.queryByRole('button', { name: '另存为 Word 文档' })).toBeNull()
  expect(calls(save)).toHaveLength(0)
})

it('处理超限、离线组件不可用和另存文件名无效分别给出可行提示', async () => {
  const { open, controls } = setup()
  await open()
  choose()
  for (const [code, message] of [
    ['TEMPLATE_BUSY', /稍后/],
    ['TEMPLATE_ENGINE_UNAVAILABLE', /本地模板组件/],
    ['TEMPLATE_TOO_LARGE', /处理上限/],
  ] as const) {
    controls.error = code
    click('预览填充')
    await screen.findByText(message)
  }
  controls.error = ''
  click('预览填充')
  await screen.findByLabelText('映射 {{project.client}}')
  controls.error = 'INVALID_INPUT'
  click('另存为 Word 文档')
  await screen.findByText(/文件名.*\.docx/)
  expect(calls(save)).toHaveLength(1)
})

it('项目名与编号组合后消歧，避开用户已用编号并保留原同名序号，预演按 ID', async () => {
  const { open, controls } = setup()
  controls.collision = true
  await open()
  const select = screen.getByLabelText('选择项目') as HTMLSelectElement
  const labels = Array.from(select.options, (o) => o.text)
  expect(new Set(labels).size).toBe(labels.length)
  expect(labels).toContain('档案项目 #1 · A-01')
  expect(labels).toContain('档案项目 #2 · A-02')
  expect(labels).toContain('甲 · A #3')
  change('选择项目', 'b')
  choose()
  click('预览填充')
  await screen.findByLabelText('映射 {{project.client}}')
  expect(calls(preview)[0]).toMatchObject({ query: { projectId: 'b' } })
})
it('项目下拉不显示用户隐藏的编号，填入隐藏字段须明确允许并重新预演', async () => {
  const { open, controls } = setup()
  controls.hiddenCode = true
  await open()
  const select = screen.getByLabelText('选择项目') as HTMLSelectElement
  expect(select.textContent).not.toContain('A-02')
  expect(select.textContent).toContain('档案项目 #2')
  choose()
  click('预览填充')
  await screen.findByLabelText('映射 {{project.code}}')
  expect(document.querySelector('.word-template')?.textContent).not.toContain('A-02')
  fireEvent.click(screen.getByLabelText('允许填入敏感字段'))
  click('预览填充')
  expect(await screen.findByText('A-02')).toBeTruthy()
  expect(select.textContent).not.toContain('A-02')
})
it.each(['zh', 'en'] as const)('模板自身风险独立于敏感字段许可，%s 核对剥离和剩余信息提示', async (language) => {
  const { open, controls } = setup('organize', language)
  await open()
  const zh = language === 'zh'
  fireEvent.change(screen.getByLabelText(zh ? '选择 DOCX 模板' : 'Choose DOCX template'), {
    target: { files: [new File(['data'], 'example.docx')] },
  })
  fireEvent.click(screen.getByLabelText(zh ? '允许填入敏感字段' : 'Include sensitive fields'))
  const button = zh ? '预览填充' : 'Preview fields'
  click(button)
  await screen.findByText(zh ? /文档属性.*缩略图.*文字.*图片/ : /properties.*thumbnail.*text.*images/i)
  controls.error = 'UNSAFE_TEMPLATE'
  click(button)
  await screen.findByText(
    zh ? /敏感信息.*批注.*页眉.*图片元数据/ : /sensitive.*comments.*headers.*image metadata/i,
  )
  expect(calls(save)).toHaveLength(0)
})
