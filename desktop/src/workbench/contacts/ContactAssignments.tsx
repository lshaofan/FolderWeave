import { useLayoutEffect, useState } from 'react'
import { errorCode } from '../../bridge/errors'
import { hubTargetResolve, type HubTodoTarget } from '../../bridge/hub'
import { hubContactAssign, hubContactReviews, hubContactUnassign, type AssignmentInput, type ContactAssignment,
  type ContactDetail, type ProjectReview } from '../../bridge/contacts'
import type { ContactsProps } from './ContactsView'

export type AssignmentPage = {
  kind: 'assign'; contactId?: string; projectId?: string; original?: ContactAssignment; target?: HubTodoTarget
  revision: number; epoch: number
}
const kinds = { project: ['项目', 'Project'], file: ['文件', 'File'], record: ['关联已有评审', 'Link existing review'], review: ['本地评审计划', 'Local review plan'], mention: ['@ 提及', '@ Mention'] }
type FileProof = NonNullable<AssignmentInput['target']>
type FileSource = { folderId: string; selector: { by: 'entry'; relPath: string[] } | { by: 'record'; stableId: string } }

function FileIdentity({ props, projectId, source, verified }: {
  props: ContactsProps; projectId: string; source: FileSource; verified?: (proof: FileProof | undefined) => void
}) {
  const { state, session, zh, stale, expired } = props
  const { folderId, selector } = source
  const root = state.projects.find(p => p.id === projectId)?.folders.find(f => f.id === folderId && f.status === 'available')
  const [name, setName] = useState<string>()
  const [file, setFile] = useState<{id:string; catalogRevision:string; relPath:string[]}>()
  const [error, setError] = useState(false)
  const [tick, setTick] = useState(0)
  const selection = JSON.stringify(selector)
  useLayoutEffect(() => {
    let live = true
    setName(undefined)
    setFile(undefined)
    setError(false)
    verified?.(undefined)
    if (!root) return
    const { spaceId, revision } = state
    void hubTargetResolve(session, { spaceId, projectId, folderId, expectedRevision: revision, kind: 'file', selector })
      .then(({ stableId, catalogRevision, relPath }) => {
        if (!live) return
        setFile({id:stableId, catalogRevision, relPath})
        setName([root.name, ...relPath].join(' / '))
        verified?.({ spaceId, projectId, folderId, kind: 'file', stableId, catalogRevision })
      }).catch(err => {
        if (!live) return
        setError(true)
        if (errorCode(err) === 'STALE_SESSION') expired()
        if (errorCode(err) === 'STALE_REVISION') stale()
      })
    return () => { live = false }
  }, [session, state.spaceId, state.revision, projectId, folderId, selection, root, tick])
  if (!root || error) return <span>{zh ? '文件暂不可用' : 'File unavailable'}
    {root && <button className="hub-btn hub-btn--sm" type="button" onClick={() => setTick(n => n + 1)}>{zh ? '重试' : 'Retry'}</button>}</span>
  if (!verified && file && props.locate) return <button type="button" className="hub-btn hub-btn--ghost"
    disabled={props.busy} onClick={() => props.locate?.(projectId, { kind: 'file', folderId, ...file })}>{name}</button>
  return <span>{name ?? (zh ? '正在核实文件…' : 'Checking file…')}</span>
}

const byRecord = (target: HubTodoTarget): FileSource => ({
  folderId: target.folderId, selector: { by: 'record', stableId: target.stableId },
})

export function Assignments({ props, contactId, assign, reviews, ownedProjects }: {
  ownedProjects: ContactsProps['state']['projects']
  reviews: ContactDetail['reviews']
  props: ContactsProps; contactId: string; assign: (a?: ContactAssignment) => void
}) {
  const { state, zh, busy, readOnly, openProject, save, session } = props
  const [pending, setPending] = useState('')
  const all = (state.contactAssignments ?? []).filter(a => a.contactId === contactId)
  const links = all.filter(a => !a.reviewId)
  const linked = all.filter(a => a.reviewId)
  // 详情只含当前联系人的评审，不能用本页行数推断整个项目内唯一。
  const targets = new Map<string, ContactDetail['reviews'][number] | null>()
  for (const review of reviews) {
    const key = JSON.stringify([review.projectId, review.id])
    targets.set(key, review.idUnique && !targets.has(key) ? review : null)
  }
  const targetOf = (a: ContactAssignment) => targets.get(JSON.stringify([a.projectId, a.reviewId]))
  const missing = linked.filter(a => !targetOf(a))
  const unassign = async (id: string) => {
    if (await save(state.revision, guard => hubContactUnassign(session, id, guard))) setPending('')
  }
  const actions = (a: ContactAssignment, projectName: string) => {
    if (readOnly) return null
    const label = projectName + ' · ' + a.role
    return <div className="hub-topbar-actions">
      {pending === a.id ? <>
        <button className="hub-btn hub-btn--sm hub-btn--danger" disabled={busy} onClick={() => void unassign(a.id)}>
          {zh ? '确认移除' : 'Confirm removal'}</button>
        <button className="hub-btn hub-btn--sm" onClick={() => setPending('')}>{zh ? '取消' : 'Cancel'}</button>
      </> : <>
        <button className="hub-btn hub-btn--sm" disabled={busy} aria-label={(zh ? '编辑指派 ' : 'Edit assignment ') + label}
          onClick={() => assign(a)}>{zh ? '编辑' : 'Edit'}</button>
        <button className="hub-btn hub-btn--sm" disabled={busy}
          aria-label={(a.reviewId ? (zh ? '解除关联 ' : 'Unlink ') : (zh ? '移除指派 ' : 'Remove assignment ')) + label}
          onClick={() => setPending(a.id)}>{a.reviewId ? (zh ? '解除关联' : 'Unlink') : (zh ? '移除' : 'Remove')}</button>
      </>}
    </div>
  }
  return <>
  {ownedProjects.length > 0 && <section className="contact-assignments" aria-label={zh ? '负责项目' : 'Projects owned'}>
    <h3>{zh ? '负责项目' : 'Projects owned'}</h3>
    {ownedProjects.map(project => <div key={project.id} className="contact-assignment">
      <button type="button" className="hub-btn hub-btn--ghost contact-owned-project" title={project.name}
        onClick={() => (props.locate ?? openProject)(project.id)}>{project.name}</button>
      {project.code && <span className="hub-pill">{project.code}</span>}
    </div>)}
  </section>}
  <section aria-label={zh ? '本地指派' : 'Local assignments'} className="contact-assignments">
    <div className="hub-topbar">
      <h3>{zh ? '本地指派' : 'Local assignments'}</h3>
      {!readOnly && <button type="button" className="hub-btn hub-btn--sm" disabled={busy} onClick={() => assign()}>
        {zh ? '添加指派' : 'Add assignment'}</button>}
    </div>
    {!links.length && !ownedProjects.length && <p>{zh ? '暂无指派' : 'No assignments'}</p>}
    {links.map(a => {
      const project = state.projects.find(p => p.id === a.projectId)
      if (!project) return null
      return <div className="contact-assignment" key={a.id}>
        <div className="contact-row">
          <button type="button" className="hub-btn hub-btn--ghost" onClick={() => (props.locate ?? openProject)(project.id)}>{project.name}</button>
          <span className="hub-pill">{kinds[a.kind][zh ? 0 : 1]}</span><strong>{a.role}</strong>
          {a.reviewTitle && <span>{a.reviewTitle}</span>}
          {a.target && a.target.spaceId === state.spaceId && a.target.projectId === project.id && a.target.kind === 'file' &&
            <FileIdentity props={props} projectId={project.id} source={byRecord(a.target)} />}
        </div>
        {actions(a, project.name)}
      </div>
    })}
  </section>
  <section aria-label={zh ? '评审记录' : 'Review history'} className="contact-assignments">
    <h3>{zh ? '评审记录' : 'Review history'}</h3>
    {!reviews.length && !missing.length && <p>{zh ? '暂无评审记录' : 'No review history'}</p>}
    {reviews.map((review, index) => {
      const project = state.projects.find(p => p.id === review.projectId)
      if (!project) return null
      const matches = linked.filter(a => targetOf(a) === review)
      return <div className="contact-assignment" key={JSON.stringify([project.id, review.id, index])}>
        <div className="contact-row">
          <button type="button" className="hub-btn hub-btn--ghost" onClick={() => (props.locate ?? openProject)(project.id)}>{project.name}</button>
          {review.idUnique && targets.get(JSON.stringify([project.id, review.id])) === review && props.locate
            ? <button type="button" className="hub-btn" disabled={busy}
                onClick={() => props.locate?.(project.id, {kind:'review', id:review.id})}>{review.title}</button>
            : <strong>{review.title}</strong>}<span>{review.stage} · {review.role}</span>
        </div>
        {matches.map(a => <div className="contact-row" key={a.id}>
          {a.role !== review.role && <span>{a.role}</span>}{actions(a, project.name)}
        </div>)}
      </div>
    })}
    {missing.map(a => {
      const project = state.projects.find(p => p.id === a.projectId)
      return project && <div className="contact-assignment" key={a.id}>
        <span>{project.name} · {a.role}</span><p>{zh ? '评审暂不可用' : 'Review unavailable'}</p>
        {actions(a, project.name)}
      </div>
    })}
  </section>
  </>
}

function useProjectReviews({ session, state, expired, stale }: ContactsProps, projectId?: string) {
  const [items, setItems] = useState<ProjectReview[]>()
  const [failed, setFailed] = useState(false)
  const [tick, setTick] = useState(0)
  useLayoutEffect(() => {
    setItems(undefined)
    setFailed(false)
    if (!projectId) return
    let live = true
    void hubContactReviews(session, { projectId, spaceId: state.spaceId, expectedRevision: state.revision })
      .then(reply => { if (live) setItems(reply) })
      .catch(err => {
        if (!live) return
        setFailed(true)
        if (errorCode(err) === 'STALE_SESSION') expired()
        if (errorCode(err) === 'STALE_REVISION') stale()
      })
    return () => { live = false }
  }, [session, state.spaceId, state.revision, projectId, tick])
  return { items, failed, retry: () => setTick(n => n + 1) }
}

function FileField({ props, projectId, original, source, resolve, verified }: {
  props: ContactsProps; projectId: string; original?: HubTodoTarget; source?: FileSource
  resolve: (source?: FileSource) => void; verified: (proof?: FileProof) => void
}) {
  const { state, zh } = props
  const roots = state.projects.find(p => p.id === projectId)?.folders.filter(f => f.status === 'available') ?? []
  const [folderId, setFolderId] = useState(roots[0]?.id ?? '')
  const [path, setPath] = useState('')
  const parts = path.split('/')
  const valid = parts.every(s => s && s !== '.' && s !== '..' && !s.includes('\\'))
  return <div data-search-dirty={!!path} className="contact-file">
    {!original && <div className="contact-fields">
      <label>{zh ? '授权目录' : 'Authorized folder'}
        <select className="hub-select" value={folderId} onChange={e => { setFolderId(e.target.value); setPath(''); resolve() }}>
          {!roots.length && <option value="">{zh ? '无可用目录' : 'No available folders'}</option>}
          {roots.map(root => <option key={root.id} value={root.id}>{root.name}</option>)}
        </select>
      </label>
      <label>{zh ? '文件相对路径' : 'Relative file path'}<input className="hub-input" value={path}
        placeholder={zh ? '例如 归档/合同.pdf' : 'Archive/Contract.pdf'}
        onChange={e => { setPath(e.target.value); resolve() }} /></label>
    </div>}
    <div className="hub-topbar-actions">
      {!original && <button className="hub-btn hub-btn--sm" type="button" disabled={!folderId || !valid || !!source}
        onClick={() => resolve({ folderId, selector: { by: 'entry', relPath: parts } })}>{zh ? '核实文件' : 'Verify file'}</button>}
      {source && <FileIdentity props={props} projectId={projectId} source={source} verified={verified} />}
    </div>
  </div>
}

export function AssignmentEditor({ props, page, done }: {
  props: ContactsProps; page: AssignmentPage; done: (contactId?: string) => void
}) {
  const { state, session, save, zh, busy } = props
  const { original, revision } = page
  const [contactId, setContactId] = useState(page.contactId ?? '')
  const [projectId, setProjectId] = useState(page.projectId ?? '')
  const [role, setRole] = useState(original?.role ?? '')
  const [review, setReview] = useState(original?.reviewTitle ?? '')
  const [kind, setKind] = useState<keyof typeof kinds>(original?.reviewId ? 'record' : original?.kind ?? (page.target ? 'file' : 'project'))
  const [reviewId, setReviewId] = useState(original?.reviewId ?? '')
  const target = original?.target ?? page.target
  const [source, setSource] = useState<FileSource | undefined>(() => target && byRecord(target))
  const [proof, setProof] = useState<FileProof>()
  const [rejected, setRejected] = useState(false)
  const valid = revision === state.revision && page.epoch === props.epoch
  const records = useProjectReviews(props, valid && kind === 'record' ? projectId : undefined)
  const selected = records.items?.some(r => r.projectId === projectId && r.id === reviewId)
  const ready = !busy && valid && !rejected && projectId && contactId && role.trim() &&
    (kind !== 'file' || proof) && (kind !== 'review' || review.trim()) && (kind !== 'record' || selected)
  const submit = async () => {
    if (!ready) return
    const input: AssignmentInput = { ...(original && { id: original.id }), contactId, projectId, role: role.trim(),
      kind: kind === 'record' ? 'review' : kind, ...(kind === 'record' && { reviewId }),
      ...(kind === 'file' && { target: proof }), ...(kind === 'review' && { reviewTitle: review.trim() }) }
    if (await save(revision, guard => hubContactAssign(session, input, guard), code => {
      if (kind === 'file' && !['DUPLICATE_ASSIGNMENT', 'INVALID_INPUT'].includes(code)) setRejected(true)
    })) done(contactId)
  }
  const changed = contactId !== (page.contactId ?? '') || projectId !== (page.projectId ?? '') ||
    role !== (original?.role ?? '') || review !== (original?.reviewTitle ?? '') || reviewId !== (original?.reviewId ?? '')
  return <form data-search-dirty={changed} className="contact-form" onSubmit={e => { e.preventDefault(); void submit() }}>
    <fieldset disabled={busy}>
      <div className="contact-fields">
        <label>{zh ? '选择联系人' : 'Contact'}<select className="hub-select" value={contactId} disabled={!!original}
          onChange={e => setContactId(e.target.value)}>
          <option value="">{zh ? '请选择' : 'Choose a contact'}</option>
          {state.contacts.map(c => <option key={c.id} value={c.id}>{[c.name, c.org].filter(Boolean).join(' · ')}</option>)}
        </select></label>
        <label>{zh ? '选择项目' : 'Project'}<select className="hub-select" disabled={!!original || !!page.target} value={projectId}
          onChange={e => { setProjectId(e.target.value); setReviewId(''); setProof(undefined); setSource(undefined) }}>
          <option value="">{zh ? '请选择' : 'Choose a project'}</option>
          {state.projects.map(p => <option key={p.id} value={p.id}>{p.name}</option>)}
        </select></label>
        <label>{zh ? '指派类型' : 'Assignment type'}<select className="hub-select" value={kind} disabled={!!original || !!page.target}
          onChange={e => { setKind(e.target.value as keyof typeof kinds); setReviewId(''); setSource(undefined); setProof(undefined) }}>
          {Object.entries(kinds).map(([id, label]) => <option key={id} value={id}>{label[zh ? 0 : 1]}</option>)}
        </select></label>
        <label>{zh ? '角色' : 'Role'}
          <input className="hub-input" maxLength={120} required list="contact-roles" value={role} onChange={e => setRole(e.target.value)}
            placeholder={zh ? '选择或输入角色' : 'Choose or enter a role'} />
          <datalist id="contact-roles">{(zh ? ['负责人', '参与人', '评审', '委托人', '联系人'] :
            ['Owner', 'Participant', 'Reviewer', 'Client', 'Contact']).map(r => <option key={r} value={r} />)}</datalist>
        </label>
        {valid && kind === 'record' && projectId && (records.failed
          ? <div role="alert"><span>{zh ? '无法读取评审' : 'Cannot load reviews'}</span>
              <button className="hub-btn hub-btn--sm" type="button" onClick={records.retry}>{zh ? '重试' : 'Retry'}</button></div>
          : !records.items ? <p role="status">{zh ? '读取评审中…' : 'Loading reviews…'}</p>
          : !records.items.length ? <p>{zh ? '此项目暂无评审' : 'No reviews for this project'}</p>
          : <label>{zh ? '已有评审' : 'Existing review'}
              <select className="hub-select" value={selected ? reviewId : ''} onChange={e => setReviewId(e.target.value)}>
                <option value="">{zh ? '请选择评审' : 'Choose a review'}</option>
                {records.items.map(r => <option value={r.id} key={r.id}>{r.title} · {r.stage}</option>)}
              </select>
            </label>)}
        {kind === 'review' && <label>{zh ? '评审名称' : 'Review title'}<input className="hub-input" value={review}
          maxLength={256} onChange={e => setReview(e.target.value)} /></label>}
      </div>
      {valid && !rejected && kind === 'file' && projectId && <FileField key={projectId} props={props} projectId={projectId} original={target}
        source={source} verified={setProof} resolve={s => { setSource(s); setProof(undefined) }} />}
      {!valid || rejected ? <p role="alert">{zh ? '工作台或授权已变化，请重新选择指派。' : 'Workspace or access changed. Select the assignment again.'}</p>
        : <p>{zh ? '仅记录在本机，不发送通知。' : 'Recorded locally. No notifications are sent.'}</p>}
      <footer className="hub-topbar-actions">
        <button className="hub-btn hub-btn--primary" disabled={!ready}>{zh ? '保存指派' : 'Save assignment'}</button>
        <button className="hub-btn" type="button" onClick={() => done(page.contactId)}>{zh ? '取消' : 'Cancel'}</button>
      </footer>
    </fieldset>
  </form>
}
