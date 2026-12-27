import { useRef, useState } from 'react'
import type { HubState } from '../../bridge/hub'
import { readHandoffFile, type HandoffImport, type HandoffPreview } from '../../bridge/hubHandoff'
import { versionLabels } from '../versions/useVisibleVersions'
import { packageName, type Translate } from './HandoffParts'
import type { HandoffReconciliation } from './HandoffHistory'

type ReceiveQuery = Omit<HandoffImport, 'spaceId' | 'expectedRevision'>
type Props = { state: HubState; t: Translate; locked: boolean; changed: () => void; dirty: (value: boolean) => void
  reconciliation?: HandoffReconciliation;
  read: (load: (current: () => boolean) => Promise<void>) => void; preflight: (query: ReceiveQuery, receive: (preview: HandoffPreview) => void) => void }

export function HandoffReceive({ state, t, locked, changed, dirty, read, preflight, reconciliation }: Props) {
  const [source, setSource] = useState<{ name: string; text: string }>()
  const [roles, setRoles] = useState<string[]>([])
  const [hasTasks, setHasTasks] = useState<boolean>()
  const [delta, setDelta] = useState(false)
  const [mapping, setMapping] = useState(new Map<string, string>())
  const [destination, setProject] = useState<{ id: string; createdAt: number }>()
  const fileInput = useRef<HTMLInputElement>(null)
  const labels = versionLabels(state.contacts.map(contact => ({ id: contact.id, name: [contact.name, contact.org].filter(Boolean).join(' · ') })))
  const projects = versionLabels(state.projects.map((project, index) => ({ id: project.id,
    name: state.prefs.fieldLabels.name?.visibility === 'hidden' ? t(`项目 ${index + 1}`, `Project ${index + 1}`) : project.name })))
  const canChooseProject = reconciliation?.kind !== 'pending' && hasTasks !== false
  const projectId = canChooseProject ? destination?.id ?? '' : ''
  const missingProject = canChooseProject && !!destination && !state.projects.some(project => project.id === destination.id && project.createdAt === destination.createdAt)
  const missingMapping = [...mapping.values()].some(id => !labels.has(id))

  function check() {
    if (!source || locked || missingProject || missingMapping) return
    preflight({ text: source.text, ...(projectId ? { projectId } : {}),
      roleMappings: Object.fromEntries(mapping) }, result => {
      const items = result.items.filter(item => item.kind === 'task' && item.change !== 'removed')
      const canMap = !result.alreadyImported && !result.recoverExport && result.kind !== 'receipt' && items.length > 0
      setHasTasks(canMap)
      setRoles(canMap ? [...new Set(items.flatMap(item => item.role ? [item.role] : []))] : [])
      if (!canMap) {
        setMapping(new Map())
        setProject(undefined)
      }
      setDelta(result.kind === 'delta')
    })
  }

  return <form className="handoff-panel" onSubmit={event => { event.preventDefault(); check() }}>
    <fieldset className="handoff-fields" disabled={locked}>
      <label>{t('选择 .fwhandoff 文件', 'Choose a .fwhandoff file')}
        <input type="file" accept=".fwhandoff" ref={fileInput} onChange={event => {
          const file = event.target.files?.[0]
          if (fileInput.current) fileInput.current.value = ''
          if (!file || locked) return
          changed()
          setSource(undefined)
          setRoles([])
          setHasTasks(undefined)
          setDelta(false)
          setMapping(new Map())
          setProject(undefined)
          dirty(false)
          read(async current => {
            const text = await readHandoffFile(file)
            if (!current()) return
            setSource({ text, name: file.name })
            dirty(true)
          })
        }} />
      </label>
      <p>{t('从本地选择交接包或回执包，最多 24 MiB。', 'Choose a local handoff or receipt package up to 24 MiB.')}</p>
      {reconciliation && <p>{t('请重选原交接包', 'Select the original handoff package')} · {packageName(reconciliation.packageId)}</p>}
      {source && <>
        <p>{source.name}</p>
        {canChooseProject && <label>{t('本地目标项目（可选）', 'Local destination project (optional)')}
          <select className="hub-select" value={missingProject ? 'missing-project' : projectId} onChange={event => {
            const project = state.projects.find(item => item.id === event.target.value)
            setProject(project ? { id: project.id, createdAt: project.createdAt } : undefined)
            changed()
          }}>
            <option value="">{hasTasks === undefined
              ? t('沿用原映射或包内项目关系', 'Use the original mapping or package relationships')
              : delta ? t('沿用基线映射（如可用）', 'Keep the baseline mapping when available')
                : t('按交接包中的项目关系', 'Use project relationships in the package')}</option>
            {missingProject && <option value="missing-project" disabled>{t('项目已失效', 'Project unavailable')}</option>}
            {[...projects].map(([id, label]) => <option key={id} value={id}>{label}</option>)}
          </select>
        </label>}
        {!!roles.length && <fieldset className="handoff-fields">
          <legend>{t('人员映射', 'Role mapping')}</legend>
          {roles.map(role => <label key={role}>{t('角色 ', 'Role ')}{role}
            <select className="hub-select" value={mapping.get(role) ?? ''}
              onChange={event => {
                const contact = event.target.value
                setMapping(previous => {
                  const next = new Map(previous)
                  if (contact) next.set(role, contact)
                  else next.delete(role)
                  return next
                })
                changed()
              }}>
              <option value="">{delta ? t('沿用基线映射（如可用）', 'Keep the baseline mapping when available') : t('不指派', 'Unassigned')}</option>
              {mapping.has(role) && !labels.has(mapping.get(role)!) && <option value={mapping.get(role)} disabled>
                {t('联系人已失效', 'Contact unavailable')}
              </option>}
              {[...labels].map(([id, label]) => <option key={id} value={id}>{label}</option>)}
            </select>
          </label>)}
        </fieldset>}
        <div className="handoff-actions"><button className="hub-btn hub-btn--primary" type="submit" disabled={missingProject || missingMapping}>
          {reconciliation?.kind === 'pending' ? t('核对已另存包', 'Verify saved package') : t('预检接收包', 'Check incoming package')}</button></div>
      </>}
    </fieldset>
  </form>
}
