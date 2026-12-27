import { useState } from 'react'
import { formatTimestamp } from './Markdown'
import { BlockEditor } from './BlockEditor'
import type { EditorProps } from './KnowledgeEditor'
import { candidates, toMarkdown } from './blocks'

export function KnowledgeHistory(props: EditorProps & { locked: boolean; close: () => void }) {
  const { page, state, zh, locked, close, onRestoreVersion } = props
  const [chosen, choose] = useState<{ id: string; revision: number }>()
  const [saving, setSaving] = useState(false)
  const version = page.versions.find((v) => v.id === chosen?.id)
  const snapshot = version ? { ...version, title: version.title ?? page.title } : undefined
  const before = toMarkdown(page).split('\n')
  const after = snapshot ? toMarkdown(snapshot).split('\n') : []
  const compare = (left: typeof page.references, right: typeof page.references) => {
    const keys = new Set((right ?? []).map((r) => JSON.stringify([r.blockId, r.kind, r.targetId])))
    return (left ?? [])
      .filter((r) => !keys.has(JSON.stringify([r.blockId, r.kind, r.targetId])))
      .map((r) => {
        const items = candidates(state, r.kind)
        const item = items.find((c) => c.id === r.targetId)
        if (!item || r.available === false) return zh ? '引用失联' : 'Unavailable reference'
        const others = items.filter((c) => c.name === item.name && c.id !== item.id)
        if (!others.length) return item.name
        let length = 6
        while (length < item.id.length && others.some((c) => c.id.slice(-length) === item.id.slice(-length)))
          length++
        return item.name + ' · #' + item.id.slice(-length)
      })
      .join(' · ')
  }
  const additions = compare(snapshot?.references, page.references)
  const removals = compare(page.references, snapshot?.references)
  const restore = async () => {
    if (!chosen || locked || saving || chosen.revision !== state.revision) return
    setSaving(true)
    if (await onRestoreVersion(page.id, chosen.id, chosen.revision)) close()
    setSaving(false)
  }
  return (
    <div className="kb-history">
      <button className="hub-btn" onClick={close}>
        {zh ? '返回编辑' : 'Back to page'}
      </button>
      {!page.versions.length && <p>{zh ? '还没有历史版本' : 'No versions yet'}</p>}
      {snapshot && version && chosen && (
        <>
          <h3>
            {zh ? '恢复预览' : 'Restore preview'} · {version.label}
          </h3>
          <p>{zh ? '恢复前会自动保留当前版。' : 'The current version will be kept before restoring.'}</p>
          <button
            className="hub-btn"
            disabled={locked || saving || chosen.revision !== state.revision}
            onClick={() => void restore()}
          >
            {zh ? '确认恢复' : 'Confirm restore'}
          </button>
          {locked && (
            <small>{zh ? '请先保存编辑或核实写入权限。' : 'Save edits and check write access first.'}</small>
          )}
          {chosen.revision !== state.revision && (
            <p role="alert">{zh ? '工作台已变化，请重新预览' : 'Workspace changed. Preview again.'}</p>
          )}
          <h4>{zh ? '版本差异' : 'Changes'}</h4>
          {version.title && version.title !== page.title && (
            <p>
              {page.title} → {version.title}
            </p>
          )}
          <pre>
            {Array.from({ length: Math.max(before.length, after.length) }, (_, i) =>
              before[i] === after[i]
                ? ''
                : [
                    before[i] !== undefined ? '- ' + before[i] : null,
                    after[i] !== undefined ? '+ ' + after[i] : null,
                  ]
                    .filter(Boolean)
                    .join('\n'),
            )
              .filter(Boolean)
              .join('\n') || (zh ? '没有正文差异' : 'No text changes')}
          </pre>
          {additions && (
            <p>
              {zh ? '新增引用' : 'Added references'} · {additions}
            </p>
          )}
          {removals && (
            <p>
              {zh ? '移除引用' : 'Removed references'} · {removals}
            </p>
          )}
          <h4>{version.title ?? page.title}</h4>
          <BlockEditor
            {...props}
            readOnly
            input={snapshot}
            preview
            versionId={version.id}
            edit={() => {}}
            follow={() => {}}
          />
        </>
      )}
      {page.versions
        .slice()
        .reverse()
        .map((v) => (
          <div key={v.id} className="kb-row">
            <strong>{v.label}</strong>
            <small>{formatTimestamp(v.savedAt)}</small>
            <button
              className="hub-btn"
              onClick={(e) => {
                choose({ id: v.id, revision: state.revision })
                e.currentTarget.closest('.kb-scroll')!.scrollTop = 0
              }}
            >
              {zh ? '恢复预览' : 'Preview restore'}
            </button>
          </div>
        ))}
    </div>
  )
}
