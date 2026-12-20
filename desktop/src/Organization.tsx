import { useEffect, useRef, useState } from 'react'
import { ArrowDown, ArrowUp, FolderClosed, FolderPlus, Plus, X } from 'lucide-react'
import type { FolderPage } from './bridge/folder'
import { errorCode } from './bridge/errors'
import { getOrganization, saveOrganization, statuses, type Details, type Edit, type OrganizationView } from './bridge/organization'
import { copy } from './OrganizationCopy'
import './styles/organization.css'

type Props = {
  session: string
  cursor: string
  language: keyof typeof copy
  generation?: string
  onClose: () => void
  onSaved: () => void
  onDirty: (dirty: boolean) => void
  onSavingChange: (saving: boolean) => void
  onExpired: () => void
  onPickFolder?: () => Promise<FolderPage | undefined | void>
}

function draft(view: OrganizationView): Edit {
  const { version, revision, details, parentId, roots } = view
  return { version, revision, details, parentId, roots: roots.map(({ id, cursor }) => ({ id, cursor })), privateOnly: false }
}

function failure(reason: unknown) {
  switch (errorCode(reason)) {
    case 'STORAGE_CHANGED': case 'IDENTITY_CHANGED': case 'STALE_PAGE': case 'STALE_REVISION':
    case 'ALREADY_EXISTS': return 'conflict'
    case 'READ_ONLY': return 'readOnly'
    case 'PROJECT_CYCLE': return 'cycle'
    case 'MISSING_ANCESTOR': return 'missing'
    case 'DUPLICATE_ROOT': return 'duplicate'
    case 'INSUFFICIENT_SPACE': return 'size'
    case 'INVALID_ORGANIZATION': return 'invalid'
    default: return 'failed'
  }
}

function normalize(details: Details): Details {
  const { name, kind, number, fields, stages, stage } = details
  return { ...details, name: name.trim(), kind: kind.trim(), number: number.trim(), stage: stage?.trim() || null,
    stages: stages.map(s => ({ ...s, name: s.name.trim() })),
    fields: fields.map(f => ({ name: f.name.trim(), value: f.value.trim() })) }
}

function invalidName(name: string, all?: { name: string }[]) {
  return !name.trim() || [...name.trim()].length > 80 || (all && all.filter(r => r.name.trim() === name.trim()).length > 1)
}

export function Organization(props: Props) {
  const { session, cursor, language, onExpired, onDirty, onSavingChange, onPickFolder } = props
  const t = copy[language]
  const [view, setView] = useState<OrganizationView>()
  const [edit, setEdit] = useState<Edit>()
  const [error, setError] = useState<ReturnType<typeof failure>>()
  const [busy, setBusy] = useState<'loading' | 'saving' | 'picking' | undefined>('loading')
  const [attempt, setAttempt] = useState(0)
  const [validate, setValidate] = useState(false)
  const composing = useRef(false)
  const pending = useRef(false)
  const live = useRef(false)
  const form = useRef<HTMLFormElement>(null)

  useEffect(() => {
    let active = true
    live.current = true
    setBusy('loading')
    setView(undefined)
    setEdit(undefined)
    setError(undefined)
    getOrganization(session, cursor).then(data => {
      if (!active) return
      setView(data)
      setEdit(draft(data))
    }).catch(reason => {
      if (!active) return
      if (errorCode(reason) === 'STALE_SESSION') onExpired()
      else setError(failure(reason))
    }).finally(() => { if (active) setBusy(undefined) })
    return () => { active = false; live.current = false }
  }, [session, cursor, attempt, onExpired])

  function update(next: Edit, source = view) {
    if (!source) return
    setError(undefined)
    setEdit(next)
    onDirty(JSON.stringify(next) !== JSON.stringify(draft(source)))
  }
  function cancel() {
    if (pending.current || composing.current) return
    onDirty(false)
    props.onClose()
  }
  async function execute(mode: 'saving' | 'picking', action: () => Promise<void>) {
    if (pending.current || !view?.canSave) return
    pending.current = true
    setBusy(mode)
    setError(undefined)
    if (mode === 'saving') onSavingChange(true)
    try {
      await action()
    } catch (reason) {
      if (!live.current) return
      if (errorCode(reason) === 'STALE_SESSION') onExpired()
      else setError(failure(reason))
    } finally {
      pending.current = false
      if (mode === 'saving') onSavingChange(false)
      if (live.current) setBusy(undefined)
    }
  }

  function pick(target: 'parent' | 'link' | number) {
    if (!onPickFolder || !edit || !view) return
    void execute('picking', async () => {
      const page = await onPickFolder()
      if (!live.current) return
      const latest = await getOrganization(session, cursor)
      if (!live.current) return
      if (latest.ownerRevision !== view.ownerRevision) throw { code: 'STORAGE_CHANGED' }
      const added = latest.choices.filter(c => !view.choices.some(old => old.cursor === c.cursor))
      const choice = page ? latest.choices.find(c => c.cursor === page.cursor) : added.length === 1 && added[0]
      if (page && !choice) throw { code: page.cursor === cursor ? 'DUPLICATE_ROOT' : 'IDENTITY_CHANGED' }
      const next = { ...edit, revision: latest.revision }
      if (choice && target === 'parent' && choice.projectId) next.parentId = choice.projectId
      if (choice && target === 'link') {
        if (edit.roots.some(r => r.cursor === choice.cursor)) throw { code: 'DUPLICATE_ROOT' }
        const restored = latest.roots.some(r => r.cursor === choice.cursor && edit.roots.some(link => link.id === r.id && !link.cursor))
        if (!restored) next.roots = [...edit.roots, { id: null, cursor: choice.cursor }]
      }
      if (choice && typeof target === 'number') {
        if (edit.roots.some((r,i) => r.cursor === choice.cursor && i !== target)) throw { code: 'DUPLICATE_ROOT' }
        next.roots = edit.roots.map((root, i) => i === target ? { ...root, cursor: choice.cursor } : root)
      }
      // 原离线根已重新授权时，沿用原来的关联 ID。
      next.roots = next.roots.map(root => {
        if (root.cursor || !root.id) return root
        const match = latest.roots.find(r => r.id === root.id)
        return match?.cursor ? { ...root, cursor: match.cursor } : root
      })
      setView(latest)
      update(next, latest)
      if (choice && target === 'parent' && !choice.projectId) setError('missing')
    })
  }

  function save() {
    if (!edit || composing.current || busy) return
    setValidate(true)
    const details = normalize(edit.details)
    if (invalidName(details.name) || details.fields.some(f => invalidName(f.name, details.fields)) ||
        details.stages.some(s => invalidName(s.name, details.stages))) {
      requestAnimationFrame(() => form.current?.querySelector<HTMLInputElement>('[aria-invalid=true]')?.focus())
      return
    }
    void execute('saving', async () => {
      await saveOrganization(session, cursor, { ...edit, details }, props.generation)
      if (live.current) {
        onDirty(false)
        props.onSaved()
      }
    })
  }

  return <section className="organization" aria-busy={!!busy}>
    <div className="org-heading">
      <h1>{view?.projectId ? t.edit : t.create}</h1>
      <button disabled={pending.current} onClick={cancel}>{view?.canSave ? t.cancel : t.cancelled}</button>
      {view?.canSave && <button disabled={!!busy} className="primary" onClick={save}>{view.projectId ? t.save : t.submit}</button>}
    </div>
    {busy && <p role="status">{t[busy]}</p>}
    {!busy && view && !view.canSave && <p role="status">{view.projectId && view.choices.some(c => c.projectId === view.projectId) ? t.duplicateProject : t.readOnly}</p>}
    {error && <p role="alert">{t[error]}{!view && <button onClick={() => setAttempt(n => n + 1)}>{t.retry}</button>}</p>}
    {view && edit && <form ref={form} className="org-body" onSubmit={e => { e.preventDefault(); save() }}
      onCompositionStart={() => { composing.current = true }} onCompositionEnd={() => { composing.current = false }}
      >
      <fieldset disabled={!!busy || !view.canSave}>
        <Editor view={view} edit={edit} t={t} change={update} validate={validate} pick={onPickFolder ? pick : undefined} />
      </fieldset>
    </form>}
  </section>
}

function Editor({ view, edit, t, change, validate, pick }: {
  view: OrganizationView; edit: Edit; t: typeof copy.zh; change: (edit: Edit) => void; validate: boolean
  pick?: (target: 'parent' | 'link' | number) => void
}) {
  const { details: d, roots, parentId } = edit
  const { stages, fields } = d
  const { choices } = view
  const patch = (part: Partial<Details>) => change({ ...edit, details: { ...d, ...part } })
  const parents = choices.filter(c => c.projectId && c.projectId !== view.projectId)
  const parent = parents.find(c => c.projectId === parentId)?.details
  const children = view.projectId ? choices.filter(c => c.parentId === view.projectId && c.details) : []
  const unused = choices.filter(c => !roots.some(r => r.cursor === c.cursor))
  const storedLocally = edit.privateOnly || view.storage === 'private'
  function move(i: number, by: number) {
    const next = [...stages]
    next.splice(i + by, 0, ...next.splice(i, 1))
    patch({ stages: next })
  }
  function invalid(name: string, all?: { name: string }[]) {
    return !!(validate && invalidName(name, all))
  }
  return <>
    <section>
      <h2>{t.about}</h2>
      <div className="org-grid">
        <label className="org-wide">{t.name}<input value={d.name} aria-label={t.name} aria-invalid={invalid(d.name)}
          onChange={e => patch({ name: e.target.value })} />
          {invalid(d.name) && <span role="alert">{t.missingName}</span>}</label>
        <label>{t.kind}<input value={d.kind} maxLength={80} onChange={e => patch({kind:e.target.value})} /></label>
        <label>{t.number}<input value={d.number} maxLength={80} onChange={e => patch({number:e.target.value})} /></label>
        <label>{t.state}<select value={d.status} onChange={e => patch({status:e.target.value as Details['status']})}>
          {statuses.map((status, i) => <option key={status} value={status}>{t.statuses[i]}</option>)}
        </select></label>
        <label>{t.phase}<select value={d.stage ?? ''} onChange={e => patch({stage:e.target.value || null})}>
          <option value="">{t.none}</option>
          {stages.map((s,i) => s.name.trim() && <option key={i} value={s.name}>{s.name}</option>)}
        </select></label>
      </div>
    </section>
    <section>
      <h2>{t.folders}</h2>
      <div className="org-line"><FolderClosed size={16} /><span>{t.main}</span><bdi>{view.primary}</bdi></div>
      {!view.projectId && view.storage === 'project' && <label className="org-line">
        <input type="checkbox" checked={edit.privateOnly} onChange={e => change({...edit,privateOnly:e.target.checked})}/>{t.private}
      </label>}
      {(!storedLocally || view.projectId || view.storage === 'private') && <p>{storedLocally ? t.private : t.local}</p>}
      {roots.map((root,i) => <div className="org-line" key={root.id ?? i}>
        <select aria-label={t.linked+' '+(i+1)} value={root.cursor ?? ''} onChange={e => change({...edit,
          roots:roots.map((r,j) => j === i ? {...r,cursor:e.target.value} : r)})}>
          {!root.cursor && <option value="">{view.roots.find(r => r.id === root.id)?.label} · {t.offline}</option>}
          {choices.map(c => <option key={c.cursor} value={c.cursor} disabled={c.cursor !== root.cursor && !unused.includes(c)}>{c.label}</option>)}
        </select>
        {pick && <button type="button" aria-label={t.reconnect+' '+(i+1)} onClick={() => pick(i)}>{t.reconnect}</button>}
        <button type="button" onClick={() => change({...edit,roots:roots.filter((_,j) => i !== j)})}>{t.unlink}</button>
      </div>)}
      <div className="org-line">
        {unused.length > 0 && <select value="" aria-label={t.link} onChange={e => change({...edit,roots:[...roots,{id:null,cursor:e.target.value}]})}>
          <option value="" disabled>{t.link}</option>
          {unused.map(c => <option key={c.cursor} value={c.cursor}>{c.label}</option>)}
        </select>}
        {pick && <button type="button" onClick={() => pick('link')}><FolderPlus/>{t.add}</button>}
      </div>
    </section>
    <section>
      <h2>{t.hierarchy}</h2>
      <div className="org-line">
        <select aria-label={t.parent} value={parentId ?? ''} onChange={e => change({...edit,parentId:e.target.value || null})}>
          <option value="">{t.independent}</option>
          {parentId && !parent && <option value={parentId}>{t.offline} · {parentId.slice(0,8)}</option>}
          {parents.map(c => <option key={c.cursor} value={c.projectId!}>{c.details?.name} · {c.label}</option>)}
        </select>
        {parentId && <button type="button" onClick={() => change({...edit,parentId:null})}>{t.detach}</button>}
        {pick && <button type="button" onClick={() => pick('parent')}>{t.pickParent}</button>}
      </div>
      {parent && !!(parent.kind || parent.fields.length || parent.stages.length) && <div className="org-line">
        <span>{t.inherit}</span>
        {parent.kind && <button type="button" onClick={() => patch({kind:parent.kind})}>{t.addType}</button>}
        {parent.fields.length > 0 && <button type="button" onClick={() => patch({
          fields:[...fields,...parent.fields.filter(source => !fields.some(f => f.name.trim() === source.name))]
        })}>{t.copyFields}</button>}
        {parent.stages.length > 0 && <button type="button" onClick={() => patch({
          stages:[...stages,...parent.stages.filter(source => !stages.some(s => s.name.trim() === source.name))]
        })}>{t.copyPhases}</button>}
      </div>}
      {children.length > 0 && <div>{t.children}
        <ul>{children.map(c => <li key={c.cursor}>{c.details?.name} · {t.statuses[statuses.indexOf(c.details!.status)]}</li>)}</ul>
      </div>}
    </section>
    <section>
      <div className="org-line"><h2>{t.fields}</h2>
        <button type="button" disabled={fields.length >= 64} onClick={() => patch({fields:[...fields,{name:'',value:''}]})}><Plus/>{t.addField}</button>
      </div>
      {fields.map((field,i) => <div key={i}>
        <div className="org-line">
          <input aria-label={t.field+' '+(i+1)} placeholder={t.field} value={field.name} aria-invalid={invalid(field.name,fields)}
            onChange={e => patch({ fields:fields.map((f,j) => i === j ? {...f,name:e.target.value} : f) })}/>
          <input aria-label={t.value+' '+(i+1)} placeholder={t.value} value={field.value} maxLength={512}
            onChange={e => patch({ fields:fields.map((f,j) => i === j ? {...f,value:e.target.value} : f) })}/>
          <button type="button" aria-label={t.remove+' '+t.field+' '+(i+1)} onClick={() => patch({fields:fields.filter((_,j) => i !== j)})}><X/></button>
        </div>
        {invalid(field.name,fields) && <span role="alert">{t.invalidItem}</span>}
      </div>)}
    </section>
    <section>
      <div className="org-line"><h2>{t.phases}</h2>
        <button type="button" disabled={stages.length >= 32} onClick={() => patch({stages:[...stages,{name:'',color:'#5467b5'}]})}><Plus/>{t.addPhase}</button>
      </div>
      {stages.map((stage,i) => <div key={i}>
        <div className="org-line">
          <input type="color" aria-label={t.color+' '+(i+1)} value={stage.color}
            onChange={e => patch({stages:stages.map((s,j) => i === j ? {...s,color:e.target.value} : s)})}/>
          <input aria-label={t.stageName+' '+(i+1)} placeholder={t.stageName} value={stage.name}
            aria-invalid={invalid(stage.name,stages)} onChange={e => patch({
              stages:stages.map((s,j) => i === j ? {...s,name:e.target.value} : s),
              stage:d.stage === stage.name ? e.target.value || null : d.stage,
            })}/>
          <button type="button" aria-label={t.up+' '+(i+1)} disabled={!i} onClick={() => move(i,-1)}><ArrowUp/></button>
          <button type="button" aria-label={t.down+' '+(i+1)} disabled={i === stages.length - 1} onClick={() => move(i,1)}><ArrowDown/></button>
          <button type="button" aria-label={t.remove+' '+t.stageName+' '+(i+1)} onClick={() => patch({
            stages:stages.filter((_,j) => i !== j),stage:d.stage === stage.name ? null : d.stage,
          })}><X/></button>
        </div>
        {invalid(stage.name,stages) && <span role="alert">{t.invalidItem}</span>}
      </div>)}
    </section>
  </>
}
