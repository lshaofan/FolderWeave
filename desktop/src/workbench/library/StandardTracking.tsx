import { useEffect, useMemo, useRef, useState } from 'react'
import { ArrowLeft, ArrowRight, ArrowUpRight } from 'lucide-react'
import { errorCode } from '../../bridge/errors'
import { hubLibraryItemUpsert, type HubLibraryItem, type HubLibraryValidity, type HubState } from '../../bridge/hub'
import { standardImpact, standardReplace, type StandardImpact } from '../../bridge/standards'
import type { LibrarySave } from '../../bridge/libraryImport'
import { standardLabels, standardMessage, statuses, visibleTargets } from './standardsModel'
import './standards.css'

export type StandardProps = {
  session: string; state: HubState; zh: boolean; busy: boolean; readOnly: boolean; save: LibrarySave
  stale: () => void; expired: () => void; back: () => void; open: (id: string) => void
}
type TrackingProps = StandardProps & {
  item: HubLibraryItem; removed: boolean; epoch: number; openProject: (id: string) => void; openKnowledge: (id: string) => void
}
function fields(item: HubLibraryItem) {
  return {
    code: item.code, sourceOrg: item.sourceOrg, date: item.date, effectiveDate: item.effectiveDate ?? '',
    expiryDate: item.expiryDate ?? '', validity: item.validity, supersededById: item.supersededById ?? '',
  }
}

function localDay() { return new Date().toDateString() }

function useImpactDay() {
  const [day, setDay] = useState(localDay)
  useEffect(() => {
    let timer: number
    function refresh() {
      window.clearTimeout(timer)
      setDay(localDay())
      const midnight = new Date()
      midnight.setHours(24, 0, 0, 0)
      timer = window.setTimeout(refresh, Math.max(1000, midnight.valueOf() - Date.now()))
    }
    refresh()
    document.addEventListener('visibilitychange', refresh)
    window.addEventListener('focus', refresh)
    return () => {
      window.clearTimeout(timer)
      document.removeEventListener('visibilitychange', refresh)
      window.removeEventListener('focus', refresh)
    }
  }, [])
  return { day, checkDay: () => {
    const current = localDay()
    if (current !== day) setDay(current)
    return current === day
  } }
}

export function StandardTracking(props: TrackingProps) {
  const { item, state, zh, readOnly, session, save, busy, back, stale, removed } = props
  const { day, checkDay } = useImpactDay()
  const [draft, setDraft] = useState<{ revision: number; values: ReturnType<typeof fields> }>()
  const [failure, setFailure] = useState('')
  const [notice, setNotice] = useState('')
  const [confirming, setConfirming] = useState(false)
  const values = draft?.values ?? fields(item)
  const changed = draft && draft.revision !== state.revision
  const labels = useMemo(() => standardLabels(state.libraryItems), [state.libraryItems])
  function edit(patch: Partial<typeof values>) {
    setNotice('')
    setFailure('')
    setDraft({ revision: draft?.revision ?? state.revision, values: { ...values, ...patch } })
  }
  async function submit() {
    if (!draft || readOnly || busy || removed) return
    if (changed) { stale(); return }
    setFailure('')
    const input = { id: item.id, ...values }
    if (await save(draft.revision, guard => hubLibraryItemUpsert(session, input, guard), setFailure)) {
      setDraft(undefined)
      setNotice(zh ? '核验已保存' : 'Verification saved')
    }
  }
  function go(fn: () => void) {
    if (busy || (draft && !window.confirm(zh ? '放弃本次未保存的核验更改？' : 'Discard unsaved verification changes?'))) return
    fn()
  }
  const disabled = readOnly || busy || !!changed || confirming || removed
  const dates = [['date', zh ? '发布日期' : 'Published'], ['effectiveDate', zh ? '实施日期' : 'Effective date'],
    ['expiryDate', zh ? '失效日期' : 'Expiry date']] as const
  return <div className="hub-page standards-page" data-search-dirty={!!draft || confirming} data-verification-draft={!!draft}>
    <header className="standards-header">
      <button className="hub-btn" disabled={busy} onClick={() => go(back)}><ArrowLeft size={15}/>{removed ? zh ? '返回资料库' : 'Back to library' : zh ? '返回资料详情' : 'Back to details'}</button>
      <h1>{zh ? '效力追踪' : 'Validity tracking'}</h1>
    </header>
    <div className="standards-body">
      <div className="standard-toolbar"><h2>{item.title}</h2>
        {!readOnly && <button className="hub-btn hub-btn--primary" disabled={!draft || disabled} onClick={() => void submit()}>
          {zh ? '保存核验' : 'Save verification'}</button>}
      </div>
      {notice && <p role="status">{notice}</p>}
      {removed ? <p role="alert">{zh ? '资料已移除，无法保存核验更改。' : 'This item was removed. Verification changes cannot be saved.'}</p>
        : (changed || failure) && <p role="alert">{standardMessage(changed ? 'STALE_REVISION' : failure, zh)}</p>}
      <fieldset className="standards-fields" disabled={disabled}>
        <label>{zh ? '编号' : 'Code'}<input className="hub-input" value={values.code} onChange={e => edit({ code: e.target.value })}/></label>
        <label>{zh ? '发布单位' : 'Issuer'}<input className="hub-input" value={values.sourceOrg} onChange={e => edit({ sourceOrg: e.target.value })}/></label>
        <label>{zh ? '效力状态' : 'Validity'}<select className="hub-select" value={values.validity} disabled={!!values.supersededById}
          onChange={e => edit({ validity: e.target.value as HubLibraryValidity })}>
          {Object.entries(statuses).map(([key, label]) => <option key={key} value={key} disabled={key === 'superseded' && !values.supersededById}>{label[zh ? 0 : 1]}</option>)}
        </select></label>
        {dates.map(([key, label]) => <label key={key}>{label}
          <input className="hub-input" type={key === 'date' && item.date && !/^\d{4}-\d{2}-\d{2}$/.test(item.date) ? 'text' : 'date'}
            placeholder="YYYY-MM-DD" value={values[key]} onChange={e => edit({ [key]: e.target.value })}/></label>)}
        <label className="standard-successor">{zh ? '被替代为' : 'Superseded by'}<select className="hub-select" value={values.supersededById}
          onChange={e => edit({ supersededById: e.target.value, validity: e.target.value ? 'superseded' : 'unverified' })}>
          <option value="">{zh ? '无后续规范' : 'No successor'}</option>
          {[...labels].filter(([id]) => id !== item.id).map(([id, name]) => <option key={id} value={id}>{name}</option>)}
        </select></label>
      </fieldset>
      {draft && <div className="standard-toolbar">
        {!removed && <p>{zh ? '保存后重新核对影响，不会自动替换引用。' : 'Saving rechecks the impact without changing references.'}</p>}
        <button className="hub-btn" disabled={busy} onClick={() => { setDraft(undefined); setFailure('') }}>{zh ? '取消核验更改' : 'Cancel changes'}</button>
      </div>}
      {!removed && <Impact key={JSON.stringify([state.revision, props.epoch, day])} checkDay={checkDay} {...props} labels={labels} dirty={!!draft}
        go={go} setConfirming={setConfirming} onReplaced={count => {
          setNotice(zh ? '已替换 ' + count + ' 项引用' : 'References updated · ' + count)
        }}/>}
    </div>
  </div>
}
function Impact(props: TrackingProps & {
  checkDay: () => boolean; labels: Map<string, string>; dirty: boolean; go: (fn: () => void) => void
  setConfirming: (open: boolean) => void; onReplaced: (count: number) => void
}) {
  const { item, session, state, zh, save, readOnly, busy, labels, dirty, go, open, stale, expired, setConfirming } = props
  const [impact, setImpact] = useState<StandardImpact>()
  const [retry, setRetry] = useState(0)
  const [failure, setFailure] = useState('')
  const [selected, setSelected] = useState<string[]>([])
  const [review, setReview] = useState(false)
  const confirm = useRef<HTMLButtonElement>(null)
  useEffect(() => {
    let active = true
    setFailure('')
    void standardImpact(session, { spaceId: state.spaceId, expectedRevision: state.revision, itemId: item.id }).then(reply => {
      if (active) setImpact(reply)
    }, err => {
      if (!active) return
      const code = String(errorCode(err) ?? 'UNKNOWN')
      setFailure(code)
      if (code === 'STALE_REVISION') stale()
      if (code === 'STALE_SESSION') expired()
    })
    return () => { active = false; setConfirming(false) }
  }, [session, state.spaceId, state.revision, item.id, retry])
  useEffect(() => { if (review) confirm.current?.focus() }, [review])
  const targets = useMemo(() => visibleTargets(state, item.id, impact?.targets ?? [], zh), [state, item.id, impact, zh])
  if (!impact) return failure ? <div className="standard-toolbar"><p role="alert">{standardMessage(failure, zh)}</p>
    <button className="hub-btn" onClick={() => setRetry(n => n + 1)}>{zh ? '重新查询' : 'Retry'}</button>
  </div> : <p role="status">{zh ? '正在核对引用…' : 'Checking references…'}</p>
  const latest = state.libraryItems.find(it => it.id === impact.latestId && it.validity === 'effective')
  const canReplace = latest && latest.id !== item.id && impact.chain.at(-1) === latest.id && !readOnly && !busy && !dirty
  const chosen = selected.flatMap(key => targets.get(key) ?? [])
  function toggleReview(value: boolean) { setReview(value); setConfirming(value); setFailure('') }
  async function replace() {
    if (!review || !canReplace || !latest || !chosen.length || chosen.length !== selected.length || !props.checkDay()) return
    const input = { itemId: item.id, replacementId: latest.id, targets: chosen.map(row => row.target) }
    if (await save(state.revision, guard => standardReplace(session, input, guard), setFailure)) {
      props.onReplaced(chosen.length)
      toggleReview(false)
      setSelected([])
    }
  }
  const chainTitle = zh ? '替代链' : 'Replacement chain'
  const impactTitle = zh ? '影响查询' : 'Impact'
  return <>
    <section aria-label={chainTitle}><h2>{chainTitle}</h2>
      <div className="standard-chain">{impact.chain.map((id, i) => <div key={id}>
        {i > 0 && <ArrowRight size={15} aria-hidden/>}
        <button className="hub-btn" disabled={id === item.id || busy || !labels.has(id) || review}
          onClick={() => go(() => open(id))}>{labels.get(id) ?? (zh ? '资料不可用' : 'Unavailable')}</button>
      </div>)}</div>
    </section>
    <section aria-label={impactTitle}>
      <div className="standard-toolbar"><h2>{impactTitle} · {targets.size}</h2>
        {!readOnly && !review && <button className="hub-btn" disabled={!canReplace || !chosen.length}
          onClick={() => toggleReview(true)}>{zh ? '替换引用' : 'Replace references'}</button>}
      </div>
      {!targets.size ? <p>{zh ? '暂无可见引用' : 'No visible references'}</p> :
        !latest && <p>{zh ? '暂无已核实且生效的后续规范。' : 'No verified successor is currently effective.'}</p>}
      {review && latest && <div className="standard-confirm">
        <strong>{labels.get(item.id)} → {labels.get(latest.id)}</strong>
        <p>{zh ? '仅替换列出的引用。知识页会保留替换前版本，原资料仍可查看。' :
          'Only the listed references change. Previous page versions and the original record remain available.'}</p>
        {chosen.map(({ label }, i) => <div key={selected[i]}>{label}</div>)}
        {failure && <p role="alert">{standardMessage(failure, zh)}</p>}
        <div className="standard-toolbar">
          <button className="hub-btn" disabled={busy} ref={confirm} onClick={() => toggleReview(false)}>{zh ? '取消替换' : 'Cancel replacement'}</button>
          <button className="hub-btn hub-btn--primary" disabled={!canReplace || !chosen.length} onClick={() => void replace()}>
            {zh ? '确认替换 ' + chosen.length + ' 项' : 'Confirm replacement · ' + chosen.length}</button>
        </div>
      </div>}
      {!review && [...targets].map(([key, { target, label }]) => <div key={key} className="standard-target">
        <label><input type="checkbox" disabled={!canReplace} checked={selected.includes(key)}
          onChange={e => setSelected(e.target.checked ? [...selected, key] : selected.filter(k => k !== key))}/>{label}</label>
        <button className="hub-btn" disabled={busy} onClick={() => target.kind === 'project'
          ? props.openProject(target.projectId) : props.openKnowledge(target.pageId)}>
          {target.kind === 'project' ? zh ? '打开项目' : 'Open project' : zh ? '打开知识页' : 'Open page'}<ArrowUpRight size={14}/></button>
      </div>)}
    </section>
  </>
}
