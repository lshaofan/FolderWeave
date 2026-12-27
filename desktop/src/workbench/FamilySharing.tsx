import { useId, useLayoutEffect, useState } from 'react'
import { errorCode } from '../bridge/errors'
import {
  hubProjectFilePreview,
  type HubProject,
  type HubFilePreviewReply,
  type HubResolvedTarget,
} from '../bridge/hub'
import { readPublic, type PublicMaterial, type SharingMode } from '../bridge/hubFamily'
import { FilePreviewDrawer, type PreviewDrawerMode } from './FilePreviewDrawer'
import type { FamilyProps, Change } from './ProjectFamily'
import { useVersionScan } from './versions/useVersionScan'
import { useVisibleVersions, versionLabels } from './versions/useVisibleVersions'

// 子项目只能看到实际共享给它的组，父子的共同依据只有已核实的组标识。
function sharedGroupLabels(records: { id: string; name: string }[]) {
  const names = new Map(records.map(({ id, name }) => [id, name]))
  const short = (id: string) => id.slice(-8)
  const suffixes = new Map<string, number>()
  for (const id of names.keys()) suffixes.set(short(id), (suffixes.get(short(id)) ?? 0) + 1)
  return new Map(
    [...names].map(([id, name]) => [id, name + ' #' + (suffixes.get(short(id)) === 1 ? short(id) : id)]),
  )
}

type Props = FamilyProps & { change: Change; refresh: () => void }
export function ShareVersion({
  project,
  child,
  state,
  session,
  zh,
  busy,
  change,
  refresh,
  cancel,
  onExpired,
  onStale,
}: Props & { child: HubProject; cancel: () => void }) {
  const { view, progress, failure, abandon } = useVersionScan({
    session,
    spaceId: state.spaceId,
    projectId: project.id,
    revision: state.revision,
    onExpired,
    onStale,
  })
  const files = useVisibleVersions(project, view)
  const groups = sharedGroupLabels(view?.groups ?? [])
  const [mode, setMode] = useState<SharingMode>('follow')
  const [groupId, setGroup] = useState('')
  const [id, choose] = useState('')
  const [rejected, reject] = useState(false)
  const group = view?.groups.find((g) => g.id === groupId)
  const candidates = group?.timeline.filter((key) => files.has(key)) ?? []
  const targetId = mode === 'follow' ? (group?.finalAvailable ? group.finalId : null) : id
  const file =
    group && !group.conflict && targetId && candidates.includes(targetId) ? files.get(targetId) : undefined
  const submit = () => {
    if (!file || busy || failure || rejected) return
    const { stableId, folderId, catalogRevision } = file
    void change(
      {
        op: 'share',
        projectId: child.id,
        parentId: project.id,
        groupId,
        mode,
        stableId,
        folderId,
        catalogRevision,
      },
      state.revision,
      (code) => {
        if (code !== 'DUPLICATE_REFERENCE') reject(true)
      },
    )
  }
  return (
    <div className="family-form">
      <h2>
        {zh ? '共享版本给 ' : 'Share a version with '}
        {child.name}
      </h2>
      <p className="hub-subtitle">
        {zh
          ? '仅允许子项目只读查看。跟随定稿会在换稿时更新，固定版本保持所选原件。'
          : 'Read-only for the subproject. Follow tracks changes to the final version. Fixed keeps the selected original.'}
      </p>
      {failure === 'CANCELLED' ? (
        <p>{zh ? '已停止核实。' : 'Checking stopped.'}</p>
      ) : failure || rejected ? (
        <p role="alert">
          {zh ? '版本无法核实，请刷新后重新选择。' : 'Could not verify the version. Refresh and select again.'}
        </p>
      ) : !view ? (
        <div role="status" className="family-line">
          {zh ? '正在核实版本…' : 'Checking versions…'} {progress?.scanned}
          <button className="hub-btn" onClick={() => abandon('CANCELLED')}>
            {zh ? '停止核实' : 'Stop checking'}
          </button>
        </div>
      ) : (
        <>
          {!!view.unavailable.length && (
            <p role="alert">
              {zh
                ? '部分目录不可用，仅显示已核实文件。'
                : 'Some folders are unavailable. Only verified files are shown.'}
            </p>
          )}
          {!view.groups.length ? (
            <p>
              {zh
                ? '上级项目暂无版本组。请先在版本组中整理文件。'
                : 'No parent groups yet. Organize files in Versions first.'}
            </p>
          ) : (
            <>
              <label>
                {zh ? '版本组' : 'Version group'}
                <select
                  className="hub-select"
                  disabled={busy}
                  value={groupId}
                  onChange={(e) => {
                    setGroup(e.target.value)
                    choose('')
                  }}
                >
                  <option value="">{zh ? '选择版本组' : 'Choose a group'}</option>
                  {view.groups.map((g) => (
                    <option key={g.id} value={g.id}>
                      {groups.get(g.id)}
                    </option>
                  ))}
                </select>
              </label>
              <div className="family-line">
                <label>
                  <input
                    type="radio"
                    disabled={busy}
                    checked={mode === 'follow'}
                    onChange={() => setMode('follow')}
                  />
                  {zh ? '跟随定稿' : 'Follow final'}
                </label>
                <label>
                  <input
                    type="radio"
                    disabled={busy}
                    checked={mode === 'fixed'}
                    onChange={() => setMode('fixed')}
                  />
                  {zh ? '固定版本' : 'Fixed version'}
                </label>
              </div>
              {group?.conflict ? (
                <p role="alert">{zh ? '版本冲突' : 'Version conflict'}</p>
              ) : (
                group && (
                  <>
                    {mode === 'fixed' && (
                      <label>
                        {zh ? '选择版本' : 'Choose version'}
                        <select
                          className="hub-select"
                          disabled={busy}
                          value={id}
                          onChange={(e) => choose(e.target.value)}
                        >
                          <option value="">{zh ? '选择已核实文件' : 'Choose a verified file'}</option>
                          {candidates.map((key) => (
                            <option key={key} value={key}>
                              {files.get(key)!.label}
                            </option>
                          ))}
                        </select>
                      </label>
                    )}
                    {file ? (
                      <strong>{file.label}</strong>
                    ) : mode === 'follow' ? (
                      <p role="alert">
                        {zh
                          ? '定稿缺失或无法核实，请先核对上级版本组。'
                          : 'Final missing or unverified. Check the parent version group.'}
                      </p>
                    ) : (
                      !candidates.length && (
                        <p role="alert">{zh ? '没有可核实的版本。' : 'No verified versions.'}</p>
                      )
                    )}
                  </>
                )
              )}
            </>
          )}
        </>
      )}
      <div className="family-line">
        <button className="hub-btn" disabled={busy} onClick={cancel}>
          {zh ? '取消' : 'Cancel'}
        </button>
        <button className="hub-btn" disabled={busy} onClick={refresh}>
          {zh ? '刷新版本' : 'Refresh versions'}
        </button>
        <button
          className="hub-btn hub-btn--primary"
          disabled={!file || busy || !!failure || rejected}
          onClick={submit}
        >
          {zh ? '确认共享' : 'Confirm sharing'}
        </button>
      </div>
    </div>
  )
}

export function PublicMaterials({
  project,
  parent,
  session,
  state,
  zh,
  change,
  refresh,
  busy,
  readOnly,
  onExpired,
  onStale,
}: Props & { parent: HubProject }) {
  const [items, setItems] = useState<PublicMaterial[]>()
  const rowPrefix = useId()
  const roots = versionLabels(parent.folders)
  const groups = sharedGroupLabels(
    (items ?? []).flatMap((item) =>
      item.target && item.groupName ? [{ id: item.groupId, name: item.groupName }] : [],
    ),
  )
  const [selected, select] = useState<{ target: HubResolvedTarget; label: string }>()
  const [failed, fail] = useState(false)
  const { spaceId, revision } = state
  const unavailable = (err: unknown) => {
    select(undefined)
    setItems(undefined)
    fail(true)
    if (errorCode(err) === 'STALE_SESSION') onExpired()
    if (errorCode(err) === 'STALE_REVISION') onStale()
  }
  useLayoutEffect(() => {
    let active = true
    void readPublic(session, { spaceId, expectedRevision: revision, projectId: project.id }, parent)
      .then((list) => {
        if (active) setItems(list)
      })
      .catch((err) => {
        if (active) unavailable(err)
      })
    return () => {
      active = false
    }
  }, [session, spaceId, revision, project.id, parent.id])
  return (
    <section className="family-shared">
      <div className="family-line">
        <h2 className="family-grow">{zh ? '公共资料' : 'Shared materials'}</h2>
        <button className="hub-btn" onClick={refresh} disabled={busy}>
          {zh ? '刷新资料' : 'Refresh materials'}
        </button>
      </div>
      {failed ? (
        <p role="alert">
          {zh ? '公共资料无法核实，请刷新后重试。' : 'Cannot verify shared materials. Refresh to retry.'}
        </p>
      ) : !items ? (
        <p role="status">{zh ? '正在核实公共资料…' : 'Checking shared materials…'}</p>
      ) : !items.length ? (
        <p className="hub-subtitle">{zh ? '上级尚未共享版本。' : 'No shared versions yet.'}</p>
      ) : (
        items.map((item, index) => {
          const description = rowPrefix + '-' + index
          const mode =
            item.mode === 'follow' ? (zh ? '跟随定稿' : 'Follow final') : zh ? '固定版本' : 'Fixed version'
          const group = item.target && groups.get(item.groupId)
          const title = group ? mode + ' · ' + group : mode + ' #' + (index + 1)
          const detail = item.target
            ? [roots.get(item.target.folderId), ...item.target.relPath].join(' / ')
            : item.status === 'noFinal'
              ? zh
                ? '定稿缺失'
                : 'Final missing'
              : item.status === 'conflict'
                ? zh
                  ? '版本冲突'
                  : 'Version conflict'
                : zh
                  ? '原件暂不可核实'
                  : 'Original unavailable'
          return (
            <div key={item.id} className="family-line family-item">
              <div className="family-grow" id={description}>
                <strong>{title}</strong>
                <div className="hub-subtitle">{detail}</div>
              </div>
              {item.target && (
                <button
                  className="hub-btn"
                  aria-describedby={description}
                  onClick={() => select({ target: item.target!, label: title + ' · ' + detail })}
                >
                  {zh ? '只读查看' : 'View read-only'}
                </button>
              )}
              {!readOnly && (
                <button
                  className="hub-btn"
                  disabled={busy}
                  aria-describedby={description}
                  onClick={() => {
                    if (
                      confirm(
                        (zh
                          ? '移除这条公共资料引用？上级原件保持不变。'
                          : 'Remove this reference? The parent original will be kept.') +
                          '\n' +
                          title +
                          '\n' +
                          detail,
                      )
                    )
                      void change(
                        { op: 'unshare', parentId: parent.id, projectId: project.id, id: item.id },
                        revision,
                      )
                  }}
                >
                  {zh ? '移除引用' : 'Remove reference'}
                </button>
              )}
            </div>
          )
        })
      )}
      {selected && (
        <>
          <div className="family-preview-label hub-subtitle">{selected.label}</div>
          <SharedPreview
            key={JSON.stringify(selected.target)}
            target={selected.target}
            session={session}
            zh={zh}
            close={() => select(undefined)}
            unavailable={unavailable}
          />
        </>
      )}
    </section>
  )
}

function SharedPreview({
  target,
  session,
  zh,
  close,
  unavailable,
}: {
  target: HubResolvedTarget
  session: string
  zh: boolean
  close: () => void
  unavailable: (err: unknown) => void
}) {
  const [reply, setReply] = useState<HubFilePreviewReply>()
  const [mode, setMode] = useState<PreviewDrawerMode>('open')
  useLayoutEffect(() => {
    let active = true
    const { spaceId, revision, projectId, folderId, relPath, stableId, catalogRevision } = target
    void hubProjectFilePreview(session, projectId, folderId, relPath, {
      spaceId,
      expectedRevision: revision,
      stableId,
      catalogRevision,
    })
      .then((next) => {
        if (!active) return
        if (
          next.folderId !== folderId ||
          JSON.stringify(next.relPath) !== JSON.stringify(relPath) ||
          next.name !== relPath.at(-1)
        )
          throw { code: 'IDENTITY_CHANGED' }
        setReply(next)
      })
      .catch((err) => {
        if (active) unavailable(err)
      })
    return () => {
      active = false
    }
  }, [session, target])
  return (
    <div className="family-preview">
      <FilePreviewDrawer
        mode={mode}
        targetKind="file"
        entry={null}
        folderId={target.folderId}
        preview={reply ?? null}
        folderSummary={null}
        loading={!reply}
        error={null}
        language={zh ? 'zh' : 'en'}
        onModeChange={(m) => (m === 'closed' ? close() : setMode(m))}
      />
    </div>
  )
}
