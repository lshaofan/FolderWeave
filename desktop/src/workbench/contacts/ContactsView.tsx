import type { SearchSelection } from '../SearchNavigation'
import { useLayoutEffect, useMemo, useState } from 'react'
import { ArrowLeft, Plus } from 'lucide-react'
import { errorCode } from '../../bridge/errors'
import type { HubState, HubTodoTarget } from '../../bridge/hub'
import {
  hubContactDelete, hubContactRead, type ContactDetail, type ContactSummary, type SaveContact,
} from '../../bridge/contacts'
import { Assignments, AssignmentEditor, type AssignmentPage } from './ContactAssignments'
import { ContactImport, ContactExport } from './ContactExchange'
import { ContactEditor } from './ContactEditor'
import './contacts.css'

export type ContactEntry = { contactId?: string; projectId: string; target?: HubTodoTarget }
export type ContactTrail = { id?: string; query: string; filters: {org:string; group:string; tag:string} }
export type ContactsProps = {
  trail?: ContactTrail
  remember?: (trail: ContactTrail) => void
  locate?: (projectId: string, target?: {kind:'review'; id:string} | {kind:'file'; id:string; folderId:string; relPath:string[]; catalogRevision:string}) => void
  onRegions?: () => void
  selection?: SearchSelection
  session: string; state: HubState; readOnly: boolean; busy: boolean; zh: boolean; save: SaveContact
  epoch: number; entry?: ContactEntry; openProject: (id: string) => void; stale: () => void; expired: () => void
}
type Page = AssignmentPage | { kind: 'import' } | { kind: 'export' } | { kind: 'book'; id?: string } | { kind: 'editor'; contact?: ContactDetail; revision: number }
export const contactName = (c: ContactSummary) => [c.name, c.org].filter(Boolean).join(' · ')
const options = (set: Set<string>) => [...set].filter(Boolean).sort((a, b) => a.localeCompare(b))
function Directory({ contacts, selected, choose, zh, trail, remember }: {
  trail?: ContactTrail; remember?: ContactsProps['remember']
  contacts: ContactSummary[]; selected?: string; choose: (id: string) => void; zh: boolean
}) {
  const [query, setQuery] = useState(trail?.query ?? '')
  const [filters, setFilters] = useState(trail?.filters ?? { org: '', group: '', tag: '' })
  useLayoutEffect(() => { remember?.({ query, filters, id: selected }) }, [query, filters, selected, remember])
  const selectors = useMemo(() => [
    ['org', zh ? '单位' : 'Organization', options(new Set(contacts.map(c => c.org ?? '')))],
    ['group', zh ? '分组' : 'Group', options(new Set(contacts.map(c => c.group ?? '')))],
    ['tag', zh ? '标签' : 'Tag', options(new Set(contacts.flatMap(c => c.tags)))],
  ] as const, [contacts, zh])
  const keyword = query.trim().toLowerCase()
  const rows = contacts.filter(c => (!filters.org || c.org === filters.org) && (!filters.group || c.group === filters.group) &&
    (!filters.tag || c.tags.includes(filters.tag)) && [c.name, c.org, c.title, c.group, ...c.tags].join(' ').toLowerCase().includes(keyword))
    .sort((a, b) => a.name.localeCompare(b.name) || (a.org ?? '').localeCompare(b.org ?? ''))
  return <aside className="contact-directory">
    <input type="search" className="hub-input" aria-label={zh ? '搜索联系人' : 'Search contacts'}
      placeholder={zh ? '搜索姓名、单位或标签' : 'Name, organization or tag'} value={query} onChange={e => setQuery(e.target.value)} />
    <div className="contact-filters">
      {selectors.map(([key, label, values]) => <select className="hub-select hub-select--sm" key={key}
        aria-label={(zh ? '筛选' : 'Filter by ') + label} value={filters[key]} onChange={e => setFilters({ ...filters, [key]: e.target.value })}>
        <option value="">{label}</option>
        {values.map(v => <option key={v} value={v}>{v}</option>)}
      </select>)}
    </div>
    <div className="contact-list">
      {!rows.length && <p>{contacts.length ? (zh ? '没有匹配的联系人' : 'No matches') : (zh ? '暂无联系人' : 'No contacts')}</p>}
      {rows.map(c => <button key={c.id} type="button" aria-label={contactName(c)} title={contactName(c)} aria-pressed={selected === c.id}
        onClick={() => choose(c.id)}><strong>{c.name}</strong>
        <span>{[c.org, c.title, c.group].filter(Boolean).join(' · ')}</span></button>)}
    </div>
  </aside>
}

function ContactProfile({ props, id, edit, removed, assign }: {
  props: ContactsProps; id: string; assign: React.ComponentProps<typeof Assignments>['assign']; edit: (c: ContactDetail) => void; removed: () => void
}) {
  const { state, session, zh, busy, readOnly, save, expired, stale } = props
  const [detail, setDetail] = useState<ContactDetail>()
  const [failed, setFailed] = useState(false)
  const [retry, setRetry] = useState(0)
  const [reveal, setReveal] = useState(false)
  const [deleting, setDeleting] = useState(false)
  useLayoutEffect(() => {
    let live = true
    setFailed(false)
    void hubContactRead(session, { contactId: id, spaceId: state.spaceId, expectedRevision: state.revision })
      .then(reply => { if (live) setDetail(reply) })
      .catch(err => {
        if (!live) return
        setFailed(true)
        if (errorCode(err) === 'STALE_SESSION') expired()
        if (errorCode(err) === 'STALE_REVISION') stale()
      })
    return () => { live = false }
  }, [session, id, state.spaceId, state.revision, retry])
  if (failed) return <div role="alert">{zh ? '无法读取联系人' : 'Cannot load contact'}
    <button type="button" className="hub-btn" onClick={() => setRetry(r => r + 1)}>{zh ? '重试' : 'Retry'}</button></div>
  if (!detail) return <p role="status">{zh ? '读取中…' : 'Loading…'}</p>
  const ownedProjects = state.projects.filter(project => project.ownerContactId === id)
  const remove = async () => {
    if (await save(state.revision, guard => hubContactDelete(session, id, guard))) removed()
  }
  return <section className="contact-profile">
    <header className="hub-topbar"><h2>{detail.name}</h2>
      {!readOnly && <button type="button" className="hub-btn" disabled={busy} onClick={() => edit(detail)}>
        {zh ? '编辑联系人' : 'Edit contact'}</button>}
    </header>
    <p>{[detail.org, detail.title, detail.group].filter(Boolean).join(' · ')}</p>
    <div className="hub-topbar-actions">{detail.tags.map(t => <span className="hub-pill" key={t}>{t}</span>)}</div>
    <button type="button" className="hub-btn hub-btn--sm" aria-expanded={reveal} onClick={() => setReveal(!reveal)}>
      {reveal ? (zh ? '隐藏联系方式' : 'Hide contact details') : (zh ? '查看联系方式' : 'Show contact details')}</button>
    {reveal && <dl>{[[zh ? '电话' : 'Phone', detail.phone], [zh ? '邮箱' : 'Email', detail.email],
      [zh ? '微信' : 'WeChat', detail.wechat], ...Object.entries(detail.customFields)].map(([k, v], i) =>
      <div key={i}><dt>{k}</dt><dd>{v || '—'}</dd></div>)}</dl>}
    <Assignments props={props} ownedProjects={ownedProjects} contactId={id} assign={assign} reviews={detail.reviews} />
    {!readOnly && <footer className="hub-topbar-actions">
      {ownedProjects.length > 0 && <p>{zh ? '删除前，请先在负责项目中更换或清空负责人。' : 'Change or clear the project owner before deleting this contact.'}</p>}
      {deleting ? <>
        <span>{zh ? '从此空间删除联系人？' : 'Delete this contact from this space?'}</span>
        <button type="button" className="hub-btn hub-btn--danger" disabled={busy} onClick={() => void remove()}>{zh ? '确认删除' : 'Confirm deletion'}</button>
        <button type="button" className="hub-btn" onClick={() => setDeleting(false)}>{zh ? '取消' : 'Cancel'}</button>
      </> : <button type="button" className="hub-btn hub-btn--ghost" disabled={busy || ownedProjects.length > 0} onClick={() => setDeleting(true)}>
        {zh ? '删除联系人' : 'Delete contact'}</button>}
    </footer>}
  </section>
}

export function ContactsView(props: ContactsProps) {
  const { state, entry, zh, busy, readOnly, session, save } = props
  const [page, setPage] = useState<Page>(() => entry && !entry.contactId && !readOnly && state.contacts.length
    ? { kind: 'assign', projectId: entry.projectId, target: entry.target, revision: state.revision, epoch: props.epoch }
    : { kind: 'book', id: props.trail?.id ?? entry?.contactId })
  const book = (id?: string) => setPage({ kind: 'book', id })
  useLayoutEffect(() => { if (props.selection) book(props.selection.id) }, [props.selection])
  const [notice, setNotice] = useState('')
  const contacts = state.contacts ?? []
  const finishExchange = (message = '') => { setNotice(message); book() }
  const title = page.kind === 'import' ? (zh ? '导入联系人' : 'Import contacts')
    : page.kind === 'export' ? (zh ? '导出联系人' : 'Export contacts')
    : page.kind === 'assign' ? (zh ? '指派联系人' : 'Assign contact')
    : page.kind === 'editor' ? page.contact ? (zh ? '编辑联系人' : 'Edit contact') : (zh ? '新建联系人' : 'New contact')
    : (zh ? '通讯录' : 'Contacts')
  return <div className="hub-page contact-page">
    <header className="hub-topbar">
      <div className="hub-topbar-title-row">
        {page.kind !== 'book' && <button type="button" className="hub-btn hub-btn--ghost" disabled={busy} aria-label={zh ? '返回通讯录' : 'Back to contacts'}
          onClick={() => book(page.kind === 'assign' ? page.contactId : page.kind === 'editor' ? page.contact?.id : undefined)}><ArrowLeft size={16} /></button>}
        {entry && <button className="hub-btn hub-btn--ghost" type="button" disabled={busy} onClick={() => props.openProject(entry.projectId)}>
          {zh ? '返回项目' : 'Back to project'}</button>}
        <h1 className="hub-title">{title}</h1>
        {page.kind === 'book' && <span className="hub-badge">{contacts.length}</span>}
        {page.kind === 'book' && props.onRegions && <button type="button" className="hub-btn" onClick={props.onRegions}>{zh ? '按地区' : 'By location'}</button>}
      </div>
      {page.kind === 'book' && !readOnly && <div className="hub-topbar-actions">
        <button type="button" className="hub-btn" disabled={busy}
          onClick={() => { setNotice(''); setPage({ kind: 'import' }) }}>{zh ? '导入联系人' : 'Import contacts'}</button>
        <button type="button" className="hub-btn" disabled={busy || !contacts.length}
          onClick={() => { setNotice(''); setPage({ kind: 'export' }) }}>{zh ? '导出联系人' : 'Export contacts'}</button>
        <button type="button" className="hub-btn hub-btn--primary" disabled={busy}
          onClick={() => { setNotice(''); setPage({ kind: 'editor', revision: state.revision }) }}>
          <Plus size={15} />{zh ? '新建联系人' : 'New contact'}</button>
      </div>}
    </header>
    {notice && <div role="status">{notice}</div>}
    {page.kind === 'import' ? <ContactImport props={props} done={finishExchange} />
      : page.kind === 'export' ? <ContactExport key={JSON.stringify([state.revision, props.epoch])} props={props} done={finishExchange} />
      : page.kind === 'assign' ? <AssignmentEditor props={props} page={page} done={book} />
      : page.kind === 'editor'
      ? <ContactEditor session={session} zh={zh} original={page.contact} revision={page.revision} save={save} busy={busy}
          done={saved => { book(page.contact?.id); if (saved) setNotice(zh ? '联系人已保存' : 'Contact saved') }} />
      : <div className="contact-book">
          <Directory trail={props.trail} remember={props.remember} contacts={contacts} selected={page.id} choose={id => { setNotice(''); book(id) }} zh={zh} />
          {page.id && contacts.some(c => c.id === page.id) ?
            <ContactProfile assign={original => {
              setNotice('')
              setPage({ kind: 'assign', original, contactId: page.id, projectId: original?.projectId ?? entry?.projectId,
                revision: state.revision, epoch: props.epoch })
            }} key={JSON.stringify([page.id, state.revision])} props={props} id={page.id}
              edit={contact => { setNotice(''); setPage({ kind: 'editor', contact, revision: state.revision }) }}
              removed={() => { book(); setNotice(zh ? '联系人已删除' : 'Contact deleted') }} />
            : <div className="contact-empty">{zh ? '选择联系人查看项目和评审' : 'Select a contact to view projects and reviews'}</div>}
        </div>}
  </div>
}
