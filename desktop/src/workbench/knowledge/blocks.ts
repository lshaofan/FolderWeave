import type { HubKnowledgeInput, HubState, KnowledgeBlock, KnowledgeReference } from '../../bridge/hub'

export const names = {
  paragraph: ['正文', 'Paragraph'],
  heading: ['标题', 'Heading'],
  bulletList: ['无序列表', 'Bulleted list'],
  orderedList: ['有序列表', 'Numbered list'],
  checklist: ['待办清单', 'Checklist'],
  table: ['表格', 'Table'],
  quote: ['引文', 'Quote'],
  code: ['代码', 'Code'],
  formula: ['公式', 'Formula'],
  callout: ['提示', 'Callout'],
  toggle: ['折叠块', 'Toggle'],
  divider: ['分隔线', 'Divider'],
  image: ['图片', 'Image'],
  attachment: ['附件', 'Attachment'],
  audio: ['音频', 'Audio'],
  video: ['视频', 'Video'],
  page: ['引用页面', 'Reference page'],
  library: ['引用规范', 'Reference standard'],
  contact: ['引用联系人', 'Reference contact'],
  project: ['引用项目', 'Reference project'],
} as const
export function block(type: KnowledgeBlock['type'], text = ''): KnowledgeBlock {
  return {
    id: crypto.randomUUID(),
    type,
    text,
    ...(type === 'table'
      ? {
          rows: [
            ['', ''],
            ['', ''],
          ],
        }
      : {}),
    ...(type === 'heading' ? { level: 2 } : {}),
    ...(type === 'checklist' ? { checked: false } : {}),
  }
}

export function candidates(state: HubState, kind: KnowledgeReference['kind']) {
  switch (kind) {
    case 'contact':
      return state.contacts.map((c) => ({ id: c.id, name: c.name, context: c.org }))
    case 'library':
      return state.libraryItems.map((c) => ({
        id: c.id,
        name: c.title,
        context: [c.code, c.sourceOrg].filter(Boolean).join(' · '),
      }))
    case 'project':
      return state.projects.map((c) => ({ id: c.id, name: c.name, context: c.code }))
    case 'page': {
      const active = state.knowledgePages.filter((p) => p.trashedAt === null)
      const titles = new Map(active.map((p) => [p.id, p.title]))
      return active.map((p) => ({
        id: p.id,
        name: p.title,
        context: [titles.get(p.parentId ?? ''), p.content.slice(0, 42)].filter(Boolean).join(' · '),
      }))
    }
  }
}

export function toMarkdown(input: HubKnowledgeInput, labels?: Map<string, string>) {
  function print(b: KnowledgeBlock): string {
    const t = b.text
    let line = t
    switch (b.type) {
      case 'heading':
        line = '#'.repeat(b.level ?? 1) + ' ' + t
        break
      case 'table':
        line = (b.rows ?? [])
          .map((row, i) => {
            const cells = row.map((c) => c.replaceAll('|', '\\|').replaceAll('\n', '<br>')).join(' | ')
            return '| ' + cells + ' |' + (i ? '' : '\n|' + row.map(() => ' --- |').join(''))
          })
          .join('\n')
        break
      case 'code':
        line = '```' + (b.language ?? '') + '\n' + t + '\n```'
        break
      case 'divider':
        line = '---'
        break
      case 'checklist':
        line = '- [' + (b.checked ? 'x' : ' ') + '] ' + t
        break
      case 'orderedList':
        line = '1. ' + t
        break
      case 'bulletList':
        line = '- ' + t
        break
      case 'callout':
      case 'quote':
        line = '> ' + t
        break
      case 'formula':
        line = '$$\n' + t + '\n$$'
        break
      default:
        if (b.attachmentName) line = '[' + b.attachmentName + '] ' + t
    }
    return [line, labels?.get(b.id), ...(b.children ?? []).map(print)].filter(Boolean).join('\n')
  }
  return input.blocks?.length ? input.blocks.map(print).join('\n\n') : (input.content ?? '')
}
