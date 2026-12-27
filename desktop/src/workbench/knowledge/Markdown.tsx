import type { ReactNode } from 'react'
type OutlineHeading = {
  id: string
  level: 1 | 2 | 3
  text: string
  lineIndex: number
}

export const ICON_CHOICES = ['📄', '📝', '📘', '📐', '🏗️', '📋', '💡', '✅', '📊', '🗂️', '🔒', '⭐']
export const COVER_PRESETS: ReadonlyArray<{ id: string; label: string; bg: string }> = [
  { id: 'slate', label: '素灰', bg: 'linear-gradient(120deg, #dde3ee 0%, #eef2f8 100%)' },
  { id: 'indigo', label: '靛青', bg: 'linear-gradient(120deg, #4654c8 0%, #7d8be8 100%)' },
  { id: 'pine', label: '松青', bg: 'linear-gradient(120deg, #226b5c 0%, #5ea898 100%)' },
  { id: 'warm', label: '纸墨', bg: 'linear-gradient(120deg, #8c5a20 0%, #d4a96a 100%)' },
]
export function formatTimestamp(ts: number): string {
  if (!ts) return ''
  const ms = ts < 1e12 ? ts * 1000 : ts
  const d = new Date(ms)
  const m = String(d.getMonth() + 1).padStart(2, '0')
  const day = String(d.getDate()).padStart(2, '0')
  const h = String(d.getHours()).padStart(2, '0')
  const min = String(d.getMinutes()).padStart(2, '0')
  return `${d.getFullYear()}-${m}-${day} ${h}:${min}`
}

export function parseOutline(content: string): OutlineHeading[] {
  const lines = content.split('\n')
  const headings: OutlineHeading[] = []
  let inFence = false
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i] ?? ''
    if (/^\s*```/.test(line)) {
      inFence = !inFence
      continue
    }
    if (inFence) continue
    const match = /^(#{1,3})\s+(.+?)\s*$/.exec(line)
    if (match) {
      const hashes = match[1] ?? '#'
      const text = match[2] ?? ''
      headings.push({
        id: `heading-${i}`,
        level: Math.min(3, hashes.length) as 1 | 2 | 3,
        text,
        lineIndex: i,
      })
    }
  }
  return headings
}

export function downloadTextFile(filename: string, content: string) {
  const blob = new Blob([content], { type: 'text/markdown;charset=utf-8' })
  const url = URL.createObjectURL(blob)
  const link = document.createElement('a')
  link.href = url
  link.download = filename
  document.body.appendChild(link)
  link.click()
  document.body.removeChild(link)
  URL.revokeObjectURL(url)
}

function renderInlineMarkdown(text: string): ReactNode[] {
  const nodes: ReactNode[] = []
  const tokenRe = /(_[^_]+_|~~[^~]+~~|\*\*[^*]+\*\*|`[^`]+`|\*[^*]+\*)/g
  let lastIndex = 0
  let match: RegExpExecArray | null
  let key = 0
  while ((match = tokenRe.exec(text)) !== null) {
    if (match.index > lastIndex) {
      nodes.push(text.slice(lastIndex, match.index))
    }
    const token = match[0]
    if (token.startsWith('~~')) nodes.push(<del key={key++}>{token.slice(2, -2)}</del>)
    else if (token.startsWith('_')) nodes.push(<em key={key++}>{token.slice(1, -1)}</em>)
    else if (token.startsWith('**') && token.endsWith('**')) {
      nodes.push(<strong key={`b-${key++}`}>{token.slice(2, -2)}</strong>)
    } else if (token.startsWith('`') && token.endsWith('`')) {
      nodes.push(
        <code
          key={`c-${key++}`}
          style={{
            padding: '1px 5px',
            borderRadius: 4,
            background: 'var(--hover)',
            fontSize: '0.9em',
            fontFamily: 'ui-monospace, SFMono-Regular, Menlo, monospace',
          }}
        >
          {token.slice(1, -1)}
        </code>,
      )
    } else if (token.startsWith('*') && token.endsWith('*')) {
      nodes.push(<em key={`i-${key++}`}>{token.slice(1, -1)}</em>)
    }
    lastIndex = match.index + token.length
  }
  if (lastIndex < text.length) {
    nodes.push(text.slice(lastIndex))
  }
  return nodes
}

export function Markdown({
  draftContent,
  readOnly,
  handleToggleCheckboxLine,
}: {
  draftContent: string
  readOnly: boolean
  handleToggleCheckboxLine: (i: number) => void
}) {
  const lines = draftContent.split('\n')
  const blocks: ReactNode[] = []
  let inFence = false
  let fenceLines: string[] = []

  const flushFence = (idx: number) => {
    blocks.push(
      <pre
        key={`code-${idx}`}
        style={{
          background: 'var(--shell)',
          border: '1px solid var(--line)',
          borderRadius: 8,
          padding: '10px 12px',
          overflowX: 'auto',
          fontSize: 12,
          fontFamily: 'ui-monospace, SFMono-Regular, Menlo, monospace',
        }}
      >
        <code>{fenceLines.join('\n')}</code>
      </pre>,
    )
    fenceLines = []
  }

  for (let i = 0; i < lines.length; i++) {
    const line = lines[i] ?? ''
    if (/^\s*```/.test(line)) {
      if (inFence) {
        inFence = false
        flushFence(i)
      } else {
        inFence = true
        fenceLines = []
      }
      continue
    }
    if (inFence) {
      fenceLines.push(line)
      continue
    }

    const hMatch = /^(#{1,3})\s+(.+?)\s*$/.exec(line)
    if (hMatch) {
      const level = (hMatch[1] ?? '#').length
      const headingText = hMatch[2] ?? ''
      const Tag = level === 1 ? 'h1' : level === 2 ? 'h2' : 'h3'
      blocks.push(
        <Tag
          key={`h-${i}`}
          data-heading-id={`heading-${i}`}
          style={{
            margin: level === 1 ? '18px 0 8px' : '14px 0 6px',
            fontSize: level === 1 ? 22 : level === 2 ? 18 : 15,
            fontWeight: 700,
            borderBottom: level === 1 ? '1px solid var(--line)' : undefined,
            paddingBottom: level === 1 ? 6 : undefined,
          }}
        >
          {renderInlineMarkdown(headingText)}
        </Tag>,
      )
      continue
    }

    const taskMatch = /^(\s*)[-*]\s+\[([ xX])\]\s*(.*)$/.exec(line)
    if (taskMatch) {
      const checked = (taskMatch[2] ?? ' ').toLowerCase() === 'x'
      const label = taskMatch[3] ?? ''
      blocks.push(
        <label
          key={`task-${i}`}
          style={{
            display: 'flex',
            alignItems: 'center',
            gap: 8,
            padding: '3px 0',
            cursor: readOnly ? 'default' : 'pointer',
            textDecoration: checked ? 'line-through' : 'none',
            color: checked ? 'var(--muted)' : 'var(--text)',
          }}
        >
          <input
            type="checkbox"
            checked={checked}
            disabled={readOnly}
            onChange={() => void handleToggleCheckboxLine(i)}
          />
          <span>{renderInlineMarkdown(label)}</span>
        </label>,
      )
      continue
    }

    const bulletMatch = /^\s*[-*]\s+(.*)$/.exec(line)
    if (bulletMatch) {
      blocks.push(
        <div key={`ul-${i}`} style={{ display: 'flex', gap: 8, padding: '2px 0 2px 8px' }}>
          <span style={{ color: 'var(--muted)' }}>•</span>
          <span>{renderInlineMarkdown(bulletMatch[1] ?? '')}</span>
        </div>,
      )
      continue
    }

    const quoteMatch = /^>\s*(.*)$/.exec(line)
    if (quoteMatch) {
      blocks.push(
        <blockquote
          key={`q-${i}`}
          style={{
            margin: '6px 0',
            padding: '6px 12px',
            borderLeft: '3px solid var(--accent)',
            background: 'var(--shell)',
            color: 'var(--muted)',
            borderRadius: '0 6px 6px 0',
          }}
        >
          {renderInlineMarkdown(quoteMatch[1] ?? '')}
        </blockquote>,
      )
      continue
    }

    if (/^---+$/.test(line.trim())) {
      blocks.push(
        <hr key={`hr-${i}`} style={{ border: 'none', borderTop: '1px solid var(--line)', margin: '12px 0' }} />,
      )
      continue
    }

    if (!line.trim()) {
      blocks.push(<div key={`sp-${i}`} style={{ height: 8 }} />)
      continue
    }

    blocks.push(
      <p key={`p-${i}`} style={{ margin: '4px 0', lineHeight: 1.7 }}>
        {renderInlineMarkdown(line)}
      </p>,
    )
  }

  if (inFence) flushFence(lines.length)
  return blocks
}

// 只为常见关键字与数字着色，不执行外部语言包或解析为 HTML。
export function CodePreview({ text }: { text: string }) {
  const tokens =
    text.length > 65536
      ? [text]
      : text.split(
          /(\b(?:const|let|var|function|import|export|type|class|return|for|if|else|while|def|from|in|async|await|fn|pub|struct|use|match|null|true|false|\d+)\b)/g,
        )
  return (
    <pre>
      <code>{tokens.map((token, i) => (i % 2 ? <strong key={i}>{token}</strong> : token))}</code>
    </pre>
  )
}
