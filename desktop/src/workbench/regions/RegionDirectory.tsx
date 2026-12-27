import { useMemo, useState } from 'react'
import { ArrowLeft, Folder, UserRound } from 'lucide-react'
import type { HubState } from '../../bridge/hub'
import { emptyFilters, filterPlaces, placeIndex } from './places'
import './regions.css'

type Props = {
  state: HubState
  zh: boolean
  back: () => void
  openProject: (id: string) => void
  openContact: (id: string) => void
}
export function RegionDirectory({ state, zh, back, openProject, openContact }: Props) {
  const index = useMemo(() => placeIndex(state, zh), [state, zh])
  const [filters, change] = useState(emptyFilters)
  const t = (cn: string, en: string) => (zh ? cn : en)
  const city = index.cities.includes(filters.city) ? filters.city : ''
  const districts = index.districts(city)
  const active = {
    city,
    district: districts.includes(filters.district) ? filters.district : '',
    stage: index.stages.has(filters.stage) ? filters.stage : '',
    role: index.roles.has(filters.role) ? filters.role : '',
    query: filters.query,
  }
  const rows = filterPlaces(index.rows, active)
  const select = (
    key: 'city' | 'district' | 'stage' | 'role',
    label: string,
    values: string[] | Map<string, string>,
  ) => (
    <label>
      {label}
      <select
        className="hub-select"
        aria-label={label}
        value={active[key]}
        title={values instanceof Map ? values.get(active[key]) : active[key] || undefined}
        onChange={(e) => change({ ...active, [key]: e.target.value, ...(key === 'city' && { district: '' }) })}
      >
        <option value="">{t('全部', 'All')}</option>
        {[...(Array.isArray(values) ? values.map((v) => [v, v] as const) : values)].map(([id, name]) => (
          <option key={id} value={id}>
            {name}
          </option>
        ))}
      </select>
    </label>
  )
  const groups = [
    {
      name: t('当地项目', 'Projects by location'),
      items: rows.filter((r) => r.kind === 'project' && r.places.length),
    },
    {
      name: t('联系人地点', 'Contacts by location'),
      items: rows.filter((r) => r.kind === 'contact' && r.places.length),
    },
    { name: t('未填地区', 'No location'), items: rows.filter((r) => !r.places.length) },
  ]
  return (
    <section className="hub-page places-page">
      <header className="hub-topbar">
        <div className="hub-topbar-title-row">
          <button className="hub-btn" aria-label={t('返回', 'Back')} onClick={back}>
            <ArrowLeft size={15} />
          </button>
          <h1 className="hub-title">{t('按地区', 'By location')}</h1>
        </div>
        <input
          type="search"
          className="hub-input"
          aria-label={t('搜索项目、联系人或地点', 'Search projects, contacts or locations')}
          placeholder={t('项目、联系人或地点', 'Project, contact or location')}
          value={active.query}
          onChange={(e) => change({ ...active, query: e.target.value })}
        />
      </header>
      <div className="places-filters">
        {select('city', t('城市', 'City'), index.cities)}
        {select('district', t('区县', 'District'), districts)}
        {select('role', t('角色', 'Role'), index.roles)}
        {select('stage', t('阶段', 'Stage'), index.stages)}
        <button
          className="hub-btn"
          disabled={!Object.values(active).some(Boolean)}
          onClick={() => change(emptyFilters)}
        >
          {t('清空筛选', 'Reset')}
        </button>
      </div>
      {!rows.length && <p role="status">{t('没有匹配的项目或联系人', 'No matching projects or contacts')}</p>}
      {groups.map(
        ({ name, items }) =>
          !!items.length && (
            <section key={name} aria-label={name} className="places-group">
              <h2>
                {name} <span className="hub-badge">{items.length}</span>
              </h2>
              {items.map((r) => {
                const project = r.kind === 'project'
                const Icon = project ? Folder : UserRound
                const info = [r.extra, r.stage && index.stages.get(r.stage), ...r.places.map((p) => p.label)]
                  .filter(Boolean)
                  .join(' · ')
                return (
                  <article key={r.kind + ':' + r.id}>
                    <button
                      type="button"
                      className="place-result"
                      onClick={() => (project ? openProject(r.id) : openContact(r.id))}
                    >
                      <Icon aria-label={project ? t('项目', 'Project') : t('联系人', 'Contact')} size={16} />
                      <strong>{r.name}</strong>
                      {info && <span>{info}</span>}
                    </button>
                    {!!r.links.length && (
                      <div className="place-links">
                        {r.links.map((l) => (
                          <button
                            type="button"
                            className="hub-btn hub-btn--sm"
                            key={JSON.stringify([l.projectId, l.contactId, l.roleKey])}
                            onClick={() => (project ? openContact(l.contactId) : openProject(l.projectId))}
                          >
                            {[
                              index.roles.get(l.roleKey),
                              project ? index.contactNames.get(l.contactId) : index.projectNames.get(l.projectId),
                            ].join(' · ')}
                          </button>
                        ))}
                      </div>
                    )}
                  </article>
                )
              })}
            </section>
          ),
      )}
    </section>
  )
}
