// @vitest-environment jsdom
import { act, cleanup, fireEvent, screen, waitFor } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { fixture, send, click } from './canvasFixture'
import type { HubKnowledgeInput, HubState } from '../bridge/hub'
vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
afterEach(() => {
  cleanup()
  send.mockReset()
})
const writes = () => send.mock.calls.filter(([cmd]) => cmd === 'hub_knowledge_upsert').map(([, args]) => args)
async function setup(configure?: (state: HubState) => void, drafts: object[] = []) {
  const { mount } = fixture()
  const original = send.getMockImplementation()!
  const state = (await original('hub_state_read', {})) as HubState
  for (const id of ['a', 'b'])
    state.knowledgePages.push({
      id,
      title: '同名知识',
      content: '正文' + id,
      parentId: null,
      icon: '📖',
      createdAt: 1,
      updatedAt: 1,
      cover: null,
      versions: [],
      favorite: false,
      trashedAt: null,
    })
  configure?.(state)
  const options = { error: '' }
  send.mockImplementation(async (cmd, args) => {
    if (cmd === 'app_quit_now' || cmd === 'window_hide_to_tray') return
    if (cmd === 'hub_knowledge_draft_read') return { drafts }
    if (cmd === 'hub_knowledge_draft_save') return (args as { query: object }).query
    if (cmd === 'hub_knowledge_draft_clear') return true
    if (cmd === 'hub_knowledge_restore_version')
      return {
        ...state,
        knowledgePageId: 'a',
        revision: 2,
        knowledgePages: state.knowledgePages.map((p) => (p.id === 'a' ? { ...p, content: '前版正文' } : p)),
      }
    if (cmd === 'hub_knowledge_upsert') {
      if (options.error) throw { code: options.error }
      const { input } = args as { input: HubKnowledgeInput }
      const pages = state.knowledgePages.map((p) =>
        p.id === input.id
          ? {
              ...p,
              ...input,
              content: input.content ?? input.blocks?.map((b) => b.text).join('\n') ?? p.content,
              updatedAt: 2,
            }
          : p,
      )
      if (!input.id) pages.push({ ...pages[0]!, id: 'other' }, { ...pages[0]!, ...input, id: 'new' })
      return { ...state, knowledgePageId: input.id ?? 'new', revision: 2, knowledgePages: pages }
    }
    return original(cmd, args)
  })
  await mount()
  click('知识库')
  fireEvent.click((await screen.findAllByText('同名知识'))[0]!)
  const editor = await screen.findByDisplayValue('正文a')
  return { state, editor, options }
}
it('失焦时写入开始编辑的修订，保存冲突不覆盖原草稿', async () => {
  const { editor, options } = await setup()
  options.error = 'STALE_REVISION'
  fireEvent.change(editor, { target: { value: '我的草稿' } })
  fireEvent.blur(editor)
  await waitFor(() =>
    expect(writes()[0]).toMatchObject({
      guard: { spaceId: 's', expectedRevision: 1 },
      input: { id: 'a', content: '我的草稿' },
    }),
  )
  expect(await screen.findByDisplayValue('我的草稿')).toBeTruthy()
  expect(await screen.findByRole('button', { name: '刷新工作台' })).toBeTruthy()
})
it('新建子页按操作回执精确打开，不选择同时新增的另一页', async () => {
  await setup()
  fireEvent.click(screen.getByText('新建子页面'))
  await screen.findByDisplayValue('未命名子页面')
  expect(writes()[0]).toMatchObject({ input: { parentId: 'a' }, guard: { expectedRevision: 1 } })
})
it('旧稿斜杠新增表格，保留原文和单元格', async () => {
  const { editor } = await setup()
  fireEvent.change(editor, { target: { value: '正文a\n/' } })
  fireEvent.click(await screen.findByRole('option', { name: /表格/ }))
  const cell = screen.getByLabelText('第 1 行第 1 列')
  fireEvent.change(cell, { target: { value: '审阅' } })
  click('保存')
  await waitFor(() =>
    expect(writes()[0]).toMatchObject({
      input: {
        id: 'a',
        blocks: [
          { type: 'paragraph', text: '正文a' },
          {
            type: 'table',
            rows: [
              ['审阅', ''],
              ['', ''],
            ],
          },
        ],
      },
    }),
  )
})

it('双括号按页面 ID 引用同名知识，生成反链后按 ID 精确返回', async () => {
  const { editor } = await setup((state) => {
    state.knowledgePages.push({ ...state.knowledgePages[1]!, id: 'c', content: '正文c', backlinkIds: ['a'] })
  })
  fireEvent.change(editor, { target: { value: '正文a[[' } })
  fireEvent.click(await screen.findByRole('option', { name: /正文c/ }))
  click('保存')
  await waitFor(() =>
    expect(writes()[0]).toMatchObject({
      input: { references: [{ kind: 'page', targetId: 'c' }], blocks: [{ text: '正文a' }, { text: '' }] },
    }),
  )
  fireEvent.click(await screen.findByRole('button', { name: /引用页面 · 同名知识/ }))
  expect(await screen.findByDisplayValue('正文c')).toBeTruthy()
  click('同名知识 · a')
  expect(await screen.findByDisplayValue('正文a')).toBeTruthy()
})
it('拖入附件只传原始字节，删除块不保留孤立上传', async () => {
  const { editor } = await setup()
  const dataTransfer = { files: [new File(['hello'], '原件.txt', { type: 'text/plain' })] }
  fireEvent.drop(editor, { dataTransfer })
  await screen.findByText(/另存附件 · 原件.txt/)
  fireEvent.click(screen.getAllByRole('button', { name: '上移块' })[1]!)
  click('保存')
  await waitFor(() =>
    expect(writes()[0]).toMatchObject({
      input: {
        blocks: [
          { type: 'attachment', attachmentName: '原件.txt', attachmentMime: 'text/plain' },
          { text: '正文a' },
        ],
        uploads: [{ dataBase64: 'aGVsbG8=' }],
      },
    }),
  )
  fireEvent.click(screen.getAllByRole('button', { name: '删除块' })[0]!)
  await waitFor(() => expect(screen.queryByText(/另存附件/)).toBeNull())
  click('保存')
  await waitFor(() => expect(writes()[1]).toMatchObject({ input: { uploads: [] }, guard: { expectedRevision: 2 } }))
})
it('草稿恢复先核对，以新草稿身份保存，原序列不被清理', async () => {
  const old = '00000000-0000-4000-8000-000000000001'
  await setup(undefined, [
    {
      draftId: old,
      seq: 5,
      baseRevision: 0,
      updatedAt: 1,
      input: { id: 'a', title: '同名知识', content: '重启后' },
    },
  ])
  fireEvent.click(await screen.findByText('查看草稿'))
  click('恢复到编辑器')
  const restored = screen.getByDisplayValue('重启后')
  fireEvent.blur(restored)
  expect(writes()).toHaveLength(0)
  click('保存')
  await waitFor(() =>
    expect(send).toHaveBeenCalledWith(
      'hub_knowledge_draft_clear',
      expect.objectContaining({
        query: expect.objectContaining({ pageId: 'a', draftId: expect.not.stringMatching(old), seq: 1 }),
      }),
    ),
  )
  expect(writes()[0]).toMatchObject({ input: { id: 'a', content: '重启后' }, guard: { expectedRevision: 1 } })
})
it('版本比较显示附件和引用变化，明确确认才写入', async () => {
  await setup((state) => {
    state.knowledgePages[0]!.versions.push({
      id: 'v',
      content: '前版正文',
      title: '前版标题',
      label: '归档',
      savedAt: 1,
      blocks: [{ id: 'b', type: 'paragraph', text: '前版正文' }],
      references: [{ blockId: 'b', kind: 'page', targetId: 'b' }],
    })
  })
  click('版本历史 (1)')
  click('恢复预览')
  expect(screen.getByText(/- 正文a/).textContent).toContain('+ 前版正文')
  expect(screen.getByText(/新增引用/)).toBeTruthy()
  expect(send.mock.calls.some(([cmd]) => cmd === 'hub_knowledge_restore_version')).toBe(false)
  click('确认恢复')
  expect(await screen.findByDisplayValue('前版正文')).toBeTruthy()
  expect(send).toHaveBeenCalledWith(
    'hub_knowledge_restore_version',
    expect.objectContaining({
      pageId: 'a',
      versionId: 'v',
      guard: expect.objectContaining({ expectedRevision: 1 }),
    }),
  )
})
it('失联引用不泄露旧 ID 且不能跳同名；编辑其他段落不清空原链接', async () => {
  await setup((state) => {
    const a = state.knowledgePages[0]!
    a.blocks = [
      { id: 'text', type: 'paragraph', text: a.content },
      { id: 'ref', type: 'paragraph', text: '' },
    ]
    a.references = [{ blockId: 'ref', kind: 'page', targetId: 'missing-secret', available: false }]
    a.icon = 'file-text'
  })
  expect(screen.queryByText('file-text')).toBeNull()
  const failed = screen.getByRole('button', { name: /引用失联/ }) as HTMLButtonElement
  expect(failed.disabled).toBe(true)
  expect(document.body.textContent).not.toContain('missing-secret')
  fireEvent.change(screen.getByDisplayValue('正文a'), { target: { value: '保留' } })
  click('保存')
  await waitFor(() =>
    expect(writes()[0]).toMatchObject({ input: { references: [{ kind: 'page', targetId: 'missing-secret' }] } }),
  )
})
it('保存中继续输入时，前一版成功不能清空新版草稿或覆盖正文', async () => {
  const { editor } = await setup()
  const original = send.getMockImplementation()!
  let finish!: () => void
  const gate = new Promise<void>((resolve) => {
    finish = resolve
  })
  send.mockImplementation(async (cmd, args) => {
    if (cmd === 'hub_knowledge_upsert') await gate
    return original(cmd, args)
  })
  fireEvent.change(editor, { target: { value: '第一版' } })
  click('保存')
  await waitFor(() => expect(writes()).toHaveLength(1))
  fireEvent.change(editor, { target: { value: '还在写第二版' } })
  await act(async () => finish())
  expect(screen.getByDisplayValue('还在写第二版')).toBe(editor)
  expect(send.mock.calls.some(([cmd]) => cmd === 'hub_knowledge_draft_clear')).toBe(false)
  click('保存')
  await waitFor(() =>
    expect(writes()[1]).toMatchObject({ guard: { expectedRevision: 2 }, input: { content: '还在写第二版' } }),
  )
})
it('较早草稿恢复后不会因切换页面而隐式覆盖现页', async () => {
  await setup(undefined, [
    {
      draftId: 'old',
      seq: 1,
      baseRevision: 0,
      updatedAt: 1,
      input: { id: 'a', title: '同名知识', content: '待对照' },
    },
  ])
  fireEvent.click(await screen.findByText('查看草稿'))
  click('恢复到编辑器')
  await act(async () => {
    click('首页')
  })
  expect(writes()).toHaveLength(0)
  expect(screen.getByDisplayValue('待对照')).toBeTruthy()
})
it('组合输入中不唤起斜杠或引用，也不会保存未确认正文', async () => {
  const { editor } = await setup()
  fireEvent.compositionStart(editor)
  fireEvent.change(editor, { target: { value: '正文a\n/' } })
  fireEvent.blur(editor)
  expect(screen.queryByRole('listbox')).toBeNull()
  expect(writes()).toHaveLength(0)
  fireEvent.compositionEnd(editor)
  fireEvent.change(editor, { target: { value: '已完成输入' } })
  click('保存')
  await waitFor(() => expect(writes()[0]).toMatchObject({ input: { content: '已完成输入' } }))
})
it('折叠块可插入子段，收起再展开时子段仍属于父块', async () => {
  await setup()
  click('插入块')
  fireEvent.click(screen.getByRole('option', { name: '折叠块' }))
  click('添加子段落')
  const body = screen.getAllByLabelText('正文')
  fireEvent.change(body[body.length - 1]!, { target: { value: '折叠内容' } })
  click('收起内容')
  expect(screen.queryByDisplayValue('折叠内容')).toBeNull()
  click('展开内容')
  expect(screen.getByDisplayValue('折叠内容')).toBeTruthy()
  click('保存')
  await waitFor(() =>
    expect(writes()[0]).toMatchObject({
      input: { blocks: [{ text: '正文a' }, { type: 'toggle', children: [{ text: '折叠内容' }] }] },
    }),
  )
})
it('粘贴网页保留强调和删除线，不能激活外部资源', async () => {
  const { editor } = await setup()
  const clipboardData = {
    files: [],
    types: ['text/html'],
    getData: (type: string) =>
      type === 'text/html' ? '<img src="https://invalid.test/file"><b>核对</b><s>废止</s>' : '',
  }
  fireEvent.paste(editor, { clipboardData })
  expect((editor as HTMLTextAreaElement).value).toContain('**核对**~~废止~~')
  click('预览')
  expect(document.querySelector('.kb-area img')).toBeNull()
  expect(document.querySelector('.kb-area strong')?.textContent).toBe('核对')
  expect(document.querySelector('.kb-area del')?.textContent).toBe('废止')
})
it('本地代码预览高亮且不执行标记，媒体入口明确区分音视频类型', async () => {
  await setup()
  click('插入块')
  expect(screen.getByRole('option', { name: '视频' })).toBeTruthy()
  expect(screen.getByRole('option', { name: '音频' })).toBeTruthy()
  fireEvent.click(screen.getByRole('option', { name: '代码' }))
  fireEvent.change(screen.getByLabelText('代码'), { target: { value: 'const view = "<script>"' } })
  click('预览')
  expect(document.querySelector('.kb-code code strong')?.textContent).toBe('const')
  expect(document.querySelector('.kb-code script')).toBeNull()
})

function linked(state: HubState, kind: 'library' | 'contact') {
  const a = state.knowledgePages[0]!
  a.blocks = [
    { id: 'first', type: 'paragraph', text: a.content },
    { id: 'ref', type: 'paragraph', text: '' },
  ]
  a.references = [{ blockId: 'ref', kind, targetId: 'second', available: true }]
  for (const id of ['first', 'second']) {
    state.contacts.push({ id, name: '同名人员', tags: [] })
    state.libraryItems.push({
      id,
      title: '同名规范',
      typeId: '',
      subcategory: '',
      date: '',
      sourceOrg: '',
      region: '',
      code: '规范-' + id,
      validity: 'unverified',
      tags: [],
      notes: '',
      storageMode: 'reference',
      attachedFileName: null,
      projectIds: [],
      createdAt: 0,
      updatedAt: 0,
    })
  }
}
it.each(['library', 'contact'] as const)('编辑后立即跟随同名 %s 引用，以本次保存回执的修订定位', async (kind) => {
  const { editor } = await setup((state) => linked(state, kind))
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd, args) =>
    cmd === 'hub_contact_read'
      ? { workspaceId: 's', id: 'second', name: '同名人员', reviews: [], tags: [], customFields: {} }
      : original(cmd, args),
  )
  fireEvent.change(editor, { target: { value: '新段落' } })
  fireEvent.click(screen.getByRole('button', { name: /引用(规范|联系人) · 同名/ }))
  if (kind === 'library') expect(await screen.findByDisplayValue('规范-second')).toBeTruthy()
  else
    await waitFor(() =>
      expect(send).toHaveBeenCalledWith(
        'hub_contact_read',
        expect.objectContaining({
          query: { contactId: 'second', spaceId: 's', expectedRevision: 2 },
        }),
      ),
    )
})
it('保存冲突时，点击既有联系人链接不能跳转旧对象', async () => {
  const { editor, options } = await setup((state) => linked(state, 'contact'))
  options.error = 'STALE_REVISION'
  fireEvent.change(editor, { target: { value: '先核对' } })
  fireEvent.click(screen.getByRole('button', { name: /引用联系人 · 同名/ }))
  await screen.findByRole('button', { name: '刷新工作台' })
  expect(screen.getByDisplayValue('先核对')).toBe(editor)
  expect(send.mock.calls.some(([cmd]) => cmd === 'hub_contact_read')).toBe(false)
})
function holdFile() {
  let finish!: () => void
  const original = FileReader.prototype.readAsDataURL
  const spy = vi.spyOn(FileReader.prototype, 'readAsDataURL').mockImplementationOnce(function (
    this: FileReader,
    file: Blob,
  ) {
    finish = () => original.call(this, file)
  })
  return { complete: () => finish(), restore: () => spy.mockRestore() }
}
it('读取附件期间仍留在本页，不保存半份版本，重复拖入与粘贴按顺序入稿', async () => {
  const { editor } = await setup()
  const reader = holdFile()
  try {
    fireEvent.drop(editor, { dataTransfer: { files: [new File(['a'], '甲.txt')] } })
    await screen.findByText(/正在读取附件/)
    fireEvent.paste(editor, { clipboardData: { files: [new File(['b'], '乙.txt')] } })
    expect((screen.getByRole('button', { name: '保存版本' }) as HTMLButtonElement).disabled).toBe(true)
    click('版本历史 (0)')
    await act(async () => {
      click('首页')
    })
    expect(screen.getByDisplayValue('正文a')).toBe(editor)
    click('待办')
    expect(screen.getByDisplayValue('正文a')).toBe(editor)
    reader.complete()
    await screen.findByText(/另存附件 · 乙.txt/)
    click('保存')
    await waitFor(() =>
      expect(writes()[0]).toMatchObject({
        input: { id: 'a', blocks: [{ text: '正文a' }, { attachmentName: '甲.txt' }, { attachmentName: '乙.txt' }] },
      }),
    )
  } finally {
    reader.restore()
  }
})
it('主动取消读取后晚到的附件不会落入下一页', async () => {
  const { editor } = await setup()
  const reader = holdFile()
  try {
    fireEvent.drop(editor, { dataTransfer: { files: [new File(['a'], '迟到.txt')] } })
    await screen.findByText(/正在读取附件/)
    click('取消读取')
    fireEvent.click(screen.getAllByText('同名知识')[1]!)
    await screen.findByDisplayValue('正文b')
    await act(async () => {
      reader.complete()
    })
    expect(screen.queryByText(/迟到.txt/)).toBeNull()
    expect(writes()).toHaveLength(0)
  } finally {
    reader.restore()
  }
})
const oldDraft = {
  draftId: 'old',
  seq: 6,
  baseRevision: 0,
  updatedAt: 1,
  input: { id: 'a', title: '旧版', content: '旧正文' },
}
it('纯文本旧稿恢复到已结构化页面，显式保存为段落，避免直接用 content 覆盖表格', async () => {
  await setup(
    (state) => {
      const page = state.knowledgePages[0]!
      page.blocks = [
        { id: 'p', type: 'paragraph', text: '正文a' },
        { id: 'table', type: 'table', text: '', rows: [['同时编辑']] },
      ]
    },
    [oldDraft],
  )
  fireEvent.click(await screen.findByText('查看草稿'))
  click('恢复到编辑器')
  expect(writes()).toHaveLength(0)
  click('保存')
  await waitFor(() =>
    expect(writes()[0]).toMatchObject({
      input: { id: 'a', blocks: [{ type: 'paragraph', text: '旧正文' }], references: [] },
      guard: { expectedRevision: 1 },
    }),
  )
  expect((writes()[0] as { input: HubKnowledgeInput }).input.content).toBeUndefined()
})
it('恢复副本快速编辑放弃，只清实际落盘序号，不删原稿', async () => {
  await setup(undefined, [oldDraft])
  fireEvent.click(await screen.findByText('查看草稿'))
  click('恢复到编辑器')
  await waitFor(() => expect(send.mock.calls.some(([cmd]) => cmd === 'hub_knowledge_draft_save')).toBe(true))
  const first = send.mock.calls.find(([cmd]) => cmd === 'hub_knowledge_draft_save')![1] as {
    query: { draftId: string; seq: number }
  }
  expect(first.query.draftId).not.toBe('old')
  fireEvent.change(screen.getByDisplayValue('旧正文'), { target: { value: '立刻放弃' } })
  const yes = vi.spyOn(window, 'confirm').mockReturnValue(true)
  try {
    click('放弃编辑')
  } finally {
    yes.mockRestore()
  }
  await waitFor(() =>
    expect(send).toHaveBeenCalledWith(
      'hub_knowledge_draft_clear',
      expect.objectContaining({
        query: { spaceId: 's', pageId: 'a', draftId: first.query.draftId, seq: 1 },
      }),
    ),
  )
  expect(screen.getByText('查看草稿')).toBeTruthy()
})
it('历史中同名目标换接用最短无歧义后缀区分', async () => {
  await setup((state) => {
    linked(state, 'contact')
    const a = state.knowledgePages[0]!
    state.contacts = [
      { id: 'a-123456', name: '同名人员', tags: [] },
      { id: 'b-123456', name: '同名人员', tags: [] },
    ]
    a.references![0]!.targetId = 'a-123456'
    a.versions.push({
      id: 'v',
      content: '',
      savedAt: 1,
      label: '旧版',
      blocks: a.blocks,
      references: [{ kind: 'contact', targetId: 'b-123456', blockId: 'ref' }],
    })
  })
  click('版本历史 (1)')
  click('恢复预览')
  expect(screen.getByText(/新增引用/).textContent).toContain('b-123456')
  expect(screen.getByText(/移除引用/).textContent).toContain('a-123456')
})

function holdNextWrite() {
  const original = send.getMockImplementation()!
  let release!: () => void
  const gate = new Promise<void>((resolve) => {
    release = resolve
  })
  send.mockImplementation(async (cmd, args) => {
    if (cmd === 'hub_knowledge_upsert') await gate
    return original(cmd, args)
  })
  return () => act(async () => release())
}
it.each(['首页', '另一页', '新建子页面', '联系人'])(
  '%s 等待保存期间拖入文件，先来的保存回执不能卸载读件中的原稿',
  async (destination) => {
    const { editor } = await setup((state) => linked(state, 'contact'))
    const finish = holdNextWrite()
    const reader = holdFile()
    try {
      if (destination !== '新建子页面') fireEvent.change(editor, { target: { value: '有新输入' } })
      if (destination === '另一页') fireEvent.click(screen.getAllByText('同名知识')[1]!)
      else if (destination === '联系人') fireEvent.click(screen.getByRole('button', { name: /引用联系人 · 同名/ }))
      else fireEvent.click(screen.getByText(destination))
      await waitFor(() => expect(writes()).toHaveLength(1))
      fireEvent.drop(editor, { dataTransfer: { files: [new File(['a'], '第二步.txt')] } })
      await screen.findByText(/正在读取附件/)
      await finish()
      expect(screen.getByText(/正在读取附件/)).toBeTruthy()
      reader.complete()
      await screen.findByText(/另存附件 · 第二步.txt/)
      click('保存')
      await waitFor(() =>
        expect(writes()[1]).toMatchObject({
          input: { id: 'a', uploads: [{ dataBase64: 'YQ==' }] },
          guard: { expectedRevision: 2 },
        }),
      )
    } finally {
      reader.restore()
    }
  },
)
it('新建子页面还没返回时继续输入，不能切走原页或吃掉新输入', async () => {
  const { editor } = await setup()
  const finish = holdNextWrite()
  fireEvent.click(screen.getByText('新建子页面'))
  await waitFor(() => expect(writes()).toHaveLength(1))
  fireEvent.change(editor, { target: { value: '子页等待时的新内容' } })
  await finish()
  expect(screen.getByDisplayValue('子页等待时的新内容')).toBe(editor)
  click('保存')
  await waitFor(() =>
    expect(writes()[1]).toMatchObject({
      input: { id: 'a', content: '子页等待时的新内容' },
      guard: { expectedRevision: 2 },
    }),
  )
})
function toggled(state: HubState) {
  const page = state.knowledgePages[0]!
  page.blocks = [
    { id: 'p', type: 'paragraph', text: '正文a' },
    {
      id: 'toggle',
      type: 'toggle',
      collapsed: true,
      text: '点击展开',
      children: [
        { id: 'file', type: 'attachment', attachmentName: '同名.txt', attachmentPath: 'prior-key', text: '' },
      ],
    },
  ]
  page.versions = [{ id: 'history', label: '早期', savedAt: 1, blocks: page.blocks, content: '' }]
}
it.each(['预览', '历史'])('%s 折叠内容只在本视图展开，读取附件核对原键并保持无写', async (mode) => {
  await setup(toggled)
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd, args) =>
    cmd === 'hub_knowledge_attachment'
      ? { name: '同名.txt', mime: 'application/octet-stream', dataBase64: 'YQ==' }
      : original(cmd, args),
  )
  if (mode === '预览') click('预览')
  else {
    click('版本历史 (1)')
    click('恢复预览')
  }
  click('展开内容')
  click('读取附件 · 同名.txt')
  await screen.findByText(/另存附件 · 同名.txt/)
  expect(send).toHaveBeenCalledWith(
    'hub_knowledge_attachment',
    expect.objectContaining({
      query: expect.objectContaining({
        expectedAttachmentPath: 'prior-key',
        blockId: 'file',
        pageId: 'a',
        versionId: mode === '历史' ? 'history' : undefined,
      }),
    }),
  )
  if (mode === '预览') click('编辑')
  else click('返回编辑')
  expect(screen.getByRole('button', { name: '展开内容' })).toBeTruthy()
  expect(screen.getByText('已保存')).toBeTruthy()
  expect(writes()).toHaveLength(0)
})
it('附件没有快照键时不按同名和块号读取当前文件', async () => {
  await setup((state) => {
    toggled(state)
    delete state.knowledgePages[0]!.blocks![1]!.children![0]!.attachmentPath
  })
  click('展开内容')
  expect(await screen.findByText(/附件暂不可用/)).toBeTruthy()
  expect(send.mock.calls.some(([cmd]) => cmd === 'hub_knowledge_attachment')).toBe(false)
})

const closeRequest = () => fireEvent(window, new Event('folderweave-window-close-requested'))
function hostFlush(token: string) {
  fireEvent(window, new CustomEvent('folderweave-knowledge-flush', { detail: { token, quit: true } }))
}
const hostResume = () => fireEvent(window, new Event('folderweave-knowledge-resume'))
function waitDraft() {
  const original = send.getMockImplementation()!
  let release!: () => void
  const gate = new Promise<void>((resolve) => {
    release = resolve
  })
  send.mockImplementation(async (cmd, args) => {
    if (cmd === 'hub_knowledge_draft_save') await gate
    return original(cmd, args)
  })
  return () => act(async () => release())
}
it.each(['quit', 'hide'] as const)('记住 %s 时首次关闭仍等待未到防抖时间的草稿确认', async (action) => {
  window.localStorage.setItem('folderweave.closePromptRemembered', 'true')
  try {
    const { editor } = await setup((state) => {
      state.prefs.closeBehavior = action
    })
    const done = waitDraft()
    fireEvent.change(editor, { target: { value: '关闭前最后一个字' } })
    closeRequest()
    const cmd = action === 'quit' ? 'app_quit_now' : 'window_hide_to_tray'
    await waitFor(() =>
      expect(send).toHaveBeenCalledWith(
        'hub_knowledge_draft_save',
        expect.objectContaining({
          query: expect.objectContaining({
            pageId: 'a',
            input: expect.objectContaining({ content: '关闭前最后一个字' }),
          }),
        }),
      ),
    )
    expect(send.mock.calls.some(([c]) => c === cmd)).toBe(false)
    await done()
    await waitFor(() => expect(send.mock.calls.some(([c]) => c === cmd)).toBe(true))
  } finally {
    window.localStorage.removeItem('folderweave.closePromptRemembered')
  }
})
it('落盘错误中止关闭，保留编辑内容；再次关闭可重试', async () => {
  const { editor } = await setup()
  const original = send.getMockImplementation()!
  let fail = true
  send.mockImplementation(async (cmd, args) => {
    if (cmd === 'hub_knowledge_draft_save' && fail) throw { code: 'STORAGE_ERROR' }
    return original(cmd, args)
  })
  fireEvent.change(editor, { target: { value: '保存失败保留' } })
  closeRequest()
  await screen.findByText(/本机草稿读写失败/)
  expect(screen.queryByText('关闭主窗口')).toBeNull()
  expect(screen.getByDisplayValue('保存失败保留')).toBe(editor)
  fail = false
  closeRequest()
  expect(await screen.findByText('关闭主窗口')).toBeTruthy()
})
it('多窗口关窗协商等待本地草稿，冻结输入，收到恢复事件后可编辑', async () => {
  const { editor } = await setup()
  const done = waitDraft()
  fireEvent.change(editor, { target: { value: '等待退出' } })
  hostFlush('active')
  await waitFor(() => expect(send.mock.calls.some(([cmd]) => cmd === 'hub_knowledge_draft_save')).toBe(true))
  expect(send.mock.calls.some(([cmd]) => cmd === 'hub_knowledge_flushed')).toBe(false)
  await done()
  await waitFor(() =>
    expect(send).toHaveBeenCalledWith('hub_knowledge_flushed', { version: 1, token: 'active', ok: true }),
  )
  expect(send).toHaveBeenCalledWith('hub_knowledge_editor', { version: 1, active: true })
  fireEvent.change(editor, { target: { value: '冻结期间输入' } })
  expect(screen.getByDisplayValue('等待退出')).toBe(editor)
  hostResume()
  fireEvent.change(editor, { target: { value: '继续输入' } })
  expect(screen.getByDisplayValue('继续输入')).toBe(editor)
})
it('协商已取消的保存回执不会答复新一轮退出', async () => {
  const { editor } = await setup()
  const done = waitDraft()
  fireEvent.change(editor, { target: { value: '旧协商' } })
  hostFlush('cancelled')
  await waitFor(() => expect(send.mock.calls.some(([cmd]) => cmd === 'hub_knowledge_draft_save')).toBe(true))
  hostResume()
  await done()
  expect(send.mock.calls.some(([cmd]) => cmd === 'hub_knowledge_flushed')).toBe(false)
  hostFlush('next')
  await waitFor(() =>
    expect(send).toHaveBeenCalledWith('hub_knowledge_flushed', { version: 1, token: 'next', ok: true }),
  )
  hostResume()
})
it('附件读取期间拒绝退出并明确提示，不丢件', async () => {
  const { editor } = await setup()
  const reader = holdFile()
  try {
    fireEvent.drop(editor, { dataTransfer: { files: [new File(['a'], '未读完.txt')] } })
    closeRequest()
    hostFlush('busy')
    await waitFor(() =>
      expect(send).toHaveBeenCalledWith('hub_knowledge_flushed', { version: 1, token: 'busy', ok: false }),
    )
    expect(screen.queryByText('关闭主窗口')).toBeNull()
    hostResume()
    reader.complete()
    await screen.findByText(/另存附件 · 未读完.txt/)
  } finally {
    reader.restore()
  }
})

it('同一事件循环内先投递附件再收到退出请求，也必须等待或拒绝退出', async () => {
  const { editor } = await setup()
  const reader = holdFile()
  try {
    await act(async () => {
      fireEvent.drop(editor, { dataTransfer: { files: [new File(['a'], '异步读取.txt')] } })
      hostFlush('synchronous')
    })
    expect(send).toHaveBeenCalledWith('hub_knowledge_flushed', { version: 1, token: 'synchronous', ok: false })
    hostResume()
    reader.complete()
    await screen.findByText(/另存附件 · 异步读取.txt/)
  } finally {
    reader.restore()
  }
})
it('旧稿附件的同块同名新件已换键，拒绝后不显示另存或按位置降级', async () => {
  await setup(toggled)
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd, args) => {
    if (cmd === 'hub_knowledge_attachment') {
      const { query } = args as { query: { expectedAttachmentPath?: string } }
      if (query.expectedAttachmentPath === 'prior-key') throw { code: 'STALE_REVISION' }
      return { name: '同名.txt', mime: 'application/octet-stream', dataBase64: 'Yg==' }
    }
    return original(cmd, args)
  })
  click('展开内容')
  click('读取附件 · 同名.txt')
  expect(await screen.findByText(/附件暂不可用/)).toBeTruthy()
  expect(screen.queryByText(/另存附件/)).toBeNull()
  expect(send.mock.calls.filter(([cmd]) => cmd === 'hub_knowledge_attachment')).toHaveLength(1)
})

function partialTable(state: HubState) {
  const page = state.knowledgePages[0]!
  page.blocks = [
    { id: 'first', type: 'paragraph', text: '正文a' },
    { id: 'table', type: 'table', text: '', rows: [['初稿']] },
  ]
}
function editPartialTable() {
  fireEvent.change(screen.getByLabelText('页面标题'), { target: { value: '' } })
  fireEvent.change(screen.getByLabelText('第 1 行第 1 列'), { target: { value: '未写入单元格' } })
}
function savedDrafts() {
  return send.mock.calls
    .filter(([cmd]) => cmd === 'hub_knowledge_draft_save')
    .map(([, args]) => (args as { query: { seq: number; draftId: string; input: HubKnowledgeInput } }).query)
}
it('标题临时清空时，主导航等待结构化草稿落盘，失败不离开，重试成功可离开', async () => {
  await setup(partialTable)
  const original = send.getMockImplementation()!
  let fail = true
  send.mockImplementation(async (cmd, args) => {
    if (cmd === 'hub_knowledge_draft_save' && fail) throw { code: 'STORAGE_ERROR' }
    return original(cmd, args)
  })
  editPartialTable()
  click('待办')
  await screen.findByText(/本机草稿读写失败/)
  expect(screen.getByDisplayValue('未写入单元格')).toBeTruthy()
  expect(writes()).toHaveLength(0)
  fail = false
  const done = waitDraft()
  const count = savedDrafts().length
  click('待办')
  await waitFor(() => expect(savedDrafts().length).toBeGreaterThan(count))
  expect(screen.getByDisplayValue('未写入单元格')).toBeTruthy()
  await done()
  await waitFor(() => expect(screen.queryByDisplayValue('未写入单元格')).toBeNull())
  expect(savedDrafts().at(-1)?.input).toMatchObject({
    title: '',
    blocks: [{ text: '正文a' }, { rows: [['未写入单元格']] }],
  })
})
it.each(['快捷键切页', '关窗', '托盘退出'])(
  '%s 不以已缓存序号为准，在其他窗口清理旧副本后用新序号重新落盘',
  async (action) => {
    await setup(partialTable)
    editPartialTable()
    await waitFor(() => expect(savedDrafts()).toHaveLength(1))
    const first = savedDrafts()[0]!
    const finish = waitDraft()
    if (action === '关窗') closeRequest()
    else if (action === '托盘退出') hostFlush('force')
    else fireEvent.keyDown(window, { key: '3', metaKey: true })
    await waitFor(() => expect(savedDrafts()).toHaveLength(2))
    expect(savedDrafts()[1]).toMatchObject({ draftId: first.draftId, seq: first.seq + 1, input: first.input })
    expect(screen.getByDisplayValue('未写入单元格')).toBeTruthy()
    expect(screen.queryByText('关闭主窗口')).toBeNull()
    expect(send.mock.calls.some(([cmd]) => cmd === 'hub_knowledge_flushed')).toBe(false)
    await finish()
    if (action === '关窗') await screen.findByText('关闭主窗口')
    else if (action === '托盘退出') {
      await waitFor(() =>
        expect(send).toHaveBeenCalledWith('hub_knowledge_flushed', { version: 1, token: 'force', ok: true }),
      )
      hostResume()
    } else await waitFor(() => expect(screen.queryByDisplayValue('未写入单元格')).toBeNull())
  },
)
it('主动放弃的清理失败后保留副本和重试按钮，拦截切页与退出，重试只清理原序号', async () => {
  await setup(undefined, [oldDraft])
  const original = send.getMockImplementation()!
  let fail = true
  send.mockImplementation(async (cmd, args) => {
    if (cmd === 'hub_knowledge_draft_clear' && fail) throw { code: 'STORAGE_ERROR' }
    return original(cmd, args)
  })
  fireEvent.click(await screen.findByText('查看草稿'))
  click('恢复到编辑器')
  await waitFor(() => expect(savedDrafts()).toHaveLength(1))
  const yes = vi.spyOn(window, 'confirm').mockReturnValue(true)
  try {
    click('放弃编辑')
  } finally {
    yes.mockRestore()
  }
  await screen.findByText('重试清理')
  expect(screen.getByDisplayValue('旧正文')).toBeTruthy()
  fireEvent.click(screen.getByRole('button', { name: '待办' }))
  await act(async () => {
    hostFlush('clear-failed')
  })
  expect(send).toHaveBeenCalledWith('hub_knowledge_flushed', { version: 1, token: 'clear-failed', ok: false })
  hostResume()
  expect(screen.getByDisplayValue('旧正文')).toBeTruthy()
  fail = false
  click('重试清理')
  expect(await screen.findByDisplayValue('正文a')).toBeTruthy()
  expect(screen.getByText('查看草稿')).toBeTruthy()
  const clears = send.mock.calls.filter(([cmd]) => cmd === 'hub_knowledge_draft_clear')
  expect(clears).toHaveLength(2)
  expect(clears[0]![1]).toEqual(clears[1]![1])
  expect(savedDrafts()).toHaveLength(1)
  expect(writes()).toHaveLength(0)
  closeRequest()
  expect(await screen.findByText('关闭主窗口')).toBeTruthy()
})

it('离开前重新确认失败时，即使之前有成功回执也必须留在编辑器', async () => {
  await setup(partialTable)
  editPartialTable()
  await waitFor(() => expect(savedDrafts()).toHaveLength(1))
  const first = savedDrafts()[0]!
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd, args) => {
    if (cmd === 'hub_knowledge_draft_save') throw { code: 'STORAGE_ERROR' }
    return original(cmd, args)
  })
  hostFlush('failed-renewal')
  await waitFor(() =>
    expect(send).toHaveBeenCalledWith('hub_knowledge_flushed', { version: 1, token: 'failed-renewal', ok: false }),
  )
  hostResume()
  expect(savedDrafts()[1]).toMatchObject({ draftId: first.draftId, seq: first.seq + 1 })
  expect(screen.getByDisplayValue('未写入单元格')).toBeTruthy()
  click('待办')
  await waitFor(() => expect(savedDrafts().length).toBeGreaterThan(2))
  expect(screen.getByDisplayValue('未写入单元格')).toBeTruthy()
  expect(writes()).toHaveLength(0)
  const attempts = savedDrafts()
  await act(async () => cleanup())
  expect(savedDrafts()).toEqual(attempts)
})

it.each(['NOT_FOUND', 'STALE_REVISION'])(
  '页面失效 %s，清理失败后可明确仅放弃本窗口输入，取消、退出和切页都不自动重发',
  async (code) => {
    const { editor, options } = await setup()
    options.error = 'STALE_REVISION'
    fireEvent.change(editor, { target: { value: '仅供本窗口核对' } })
    fireEvent.blur(editor)
    await screen.findByRole('button', { name: '刷新工作台' })
    expect(savedDrafts()).toHaveLength(1)
    const original = send.getMockImplementation()!
    send.mockImplementation(async (cmd, args) => {
      if (cmd === 'hub_knowledge_draft_save' || cmd === 'hub_knowledge_draft_clear') throw { code }
      return original(cmd, args)
    })
    closeRequest()
    await screen.findByText(/本机草稿读写失败/)
    const confirm = vi
      .spyOn(window, 'confirm')
      .mockReturnValueOnce(true)
      .mockReturnValueOnce(false)
      .mockReturnValueOnce(true)
    try {
      click('放弃编辑')
      const drop = await screen.findByRole('button', { name: '仅放弃本窗口输入' })
      const attempts = () =>
        send.mock.calls.filter(([cmd]) =>
          ['hub_knowledge_draft_save', 'hub_knowledge_draft_clear', 'hub_knowledge_upsert'].includes(String(cmd)),
        )
      const before = attempts()
      expect(before.filter(([cmd]) => cmd === 'hub_knowledge_draft_clear')).toHaveLength(1)
      fireEvent.click(drop)
      expect(confirm.mock.calls[1]?.[0]).toMatch(/本机草稿.*未.*清除.*可能.*出现/)
      expect(screen.getByDisplayValue('仅供本窗口核对')).toBeTruthy()
      expect(screen.getByText('重试清理')).toBeTruthy()
      fireEvent.click(drop)
      expect(await screen.findByDisplayValue('正文a')).toBeTruthy()
      expect(screen.getByText(/本机草稿.*未.*清除.*可能.*出现/)).toBeTruthy()
      expect(screen.queryByText('已保存')).toBeNull()
      hostFlush('released')
      await waitFor(() =>
        expect(send).toHaveBeenCalledWith('hub_knowledge_flushed', { version: 1, token: 'released', ok: true }),
      )
      hostResume()
      click('待办')
      await waitFor(() => expect(screen.queryByDisplayValue('正文a')).toBeNull())
      expect(attempts()).toEqual(before)
    } finally {
      confirm.mockRestore()
    }
  },
)
it('清空标题后即使本机已暂存也可主动放弃，不写回空标题', async () => {
  await setup(partialTable)
  editPartialTable()
  await waitFor(() => expect(savedDrafts()).toHaveLength(1))
  const confirm = vi.spyOn(window, 'confirm').mockReturnValue(true)
  try {
    click('放弃编辑')
  } finally {
    confirm.mockRestore()
  }
  expect(await screen.findByDisplayValue('初稿')).toBeTruthy()
  expect(writes()).toHaveLength(0)
  expect(send.mock.calls.filter(([cmd]) => cmd === 'hub_knowledge_draft_clear')).toHaveLength(1)
})
it('本机草稿和正式保存均失败时可取消重试，再由用户确认放弃，真正写入期间不可取消', async () => {
  const { editor, options } = await setup()
  options.error = 'STORAGE_ERROR'
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd, args) => {
    if (cmd === 'hub_knowledge_draft_save') throw { code: 'STORAGE_ERROR' }
    return original(cmd, args)
  })
  const finish = holdNextWrite()
  fireEvent.change(editor, { target: { value: '保留到主动确认' } })
  fireEvent.blur(editor)
  await screen.findByText(/本机草稿读写失败/)
  expect(screen.queryByText('取消重试')).toBeNull()
  expect((screen.getByText('放弃编辑') as HTMLButtonElement).disabled).toBe(true)
  await finish()
  await screen.findByText('重试保存')
  click('取消重试')
  await waitFor(() => expect((screen.getByText('放弃编辑') as HTMLButtonElement).disabled).toBe(false))
  expect(screen.getByDisplayValue('保留到主动确认')).toBeTruthy()
  expect(screen.queryByText('重试保存')).toBeNull()
  const confirm = vi.spyOn(window, 'confirm').mockReturnValueOnce(false).mockReturnValueOnce(true)
  try {
    click('放弃编辑')
    expect(screen.getByDisplayValue('保留到主动确认')).toBeTruthy()
    click('放弃编辑')
    expect(await screen.findByDisplayValue('正文a')).toBeTruthy()
  } finally {
    confirm.mockRestore()
  }
  expect(writes()).toHaveLength(1)
  expect(send.mock.calls.some(([cmd]) => cmd === 'hub_knowledge_draft_clear')).toBe(false)
  closeRequest()
  expect(await screen.findByText('关闭主窗口')).toBeTruthy()
})

it('纯文本父子页导出前提示层级损失，取消不保存副本', async () => {
  await setup(state => { state.knowledgePages[1]!.parentId = 'a' })
  click('首页')
  await screen.findByText('导出与外部笔记')
  const confirm = vi.spyOn(window, 'confirm').mockReturnValue(false)
  const download = vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(() => {})
  try {
    fireEvent.click(await screen.findByRole('button', { name: '导出 Markdown' }))
    expect(confirm.mock.calls[0]?.[0]).toMatch(/层级/)
    expect(download).not.toHaveBeenCalled()
  } finally { confirm.mockRestore(); download.mockRestore() }
})

it('阅读副本默认不含任何页面或附件，同名页分开授权', async () => {
  await setup()
  click('首页')
  fireEvent.click(await screen.findByText('导出与外部笔记'))
  const save = await screen.findByRole('button', {name: '另存副本'})
  expect((save as HTMLButtonElement).disabled).toBe(true)
  fireEvent.click(screen.getByRole('checkbox', {name: /正文b/}))
  fireEvent.click(save)
  await waitFor(() => expect(send.mock.calls.find(([cmd]) => cmd === 'hub_knowledge_reading_copy')?.[1])
    .toMatchObject({query: {pageIds: ['b'], includeAttachments: false}}))
})
