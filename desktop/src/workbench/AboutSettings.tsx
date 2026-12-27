import { useState } from 'react'
import { RefreshCw } from 'lucide-react'
import projectLicense from '../../../LICENSE?raw'
import projectNotice from '../../../NOTICE?raw'
import mark from '../mark.svg'
import './aboutSettings.css'

type Language = 'zh' | 'en'

const PROJECT_ADDRESS = 'https://github.com/lshaofan/FolderWeave'

type ComponentNotice = { label: string; evidence: string; licenseTexts: string[] }

function indexNotices(fullText: string) {
  const [inventory = '', ...documents] = fullText.replaceAll('\r\n', '\n')
    .split(/^===== (notice-\d+|MPL-2\.0) =====$/gm)
  const licenseTexts = new Map<string, string>()
  for (let index = 0; index < documents.length; index += 2) {
    const id = documents[index]
    const text = documents[index + 1]
    if (id && text) licenseTexts.set(id, `===== ${id} =====\n${text.trim()}`)
  }

  // 清单中的声明编号指向去重后的许可正文。
  const beforeEvidenceGaps = inventory.split('\nEvidence gaps\n', 1)[0] ?? ''
  return beforeEvidenceGaps.split(/^(?=(?:cargo|npm|generic)\/\S+ — )/m).slice(1).map(section => {
    const evidence = section.trim()
    const label = evidence.slice(0, evidence.indexOf(' — '))
    const references = new Set(Array.from(evidence.matchAll(/ → (notice-\d+|MPL-2\.0)$/gm), match => match[1]))
    if (evidence.includes('\nMPL-2.0 source: ')) references.add('MPL-2.0')
    return { label, evidence, licenseTexts: Array.from(references).flatMap(id => {
      const text = id && licenseTexts.get(id)
      return text ? [text] : []
    }) }
  })
}

function LicenseText({ label, text }: { label: string; text: string }) {
  return <pre className="folderweave-about-document" lang="en" role="region" aria-label={label} tabIndex={0}>{text}</pre>
}

function ProjectDisclosure({ label, text }: { label: string; text: string }) {
  return <details className="folderweave-about-disclosure">
    <summary>{label}</summary>
    <LicenseText label={label} text={text} />
  </details>
}

type NoticeLoad = { status: 'idle' | 'loading' | 'error' }
  | { status: 'ready'; fullText: string; components: ComponentNotice[] }

function ThirdPartyNotices({ language }: { language: Language }) {
  const zh = language === 'zh'
  const [load, setLoad] = useState<NoticeLoad>({ status: 'idle' })
  const [query, setQuery] = useState('')
  const [selectedLabel, setSelectedLabel] = useState('')
  const [fullOpen, setFullOpen] = useState(false)
  const normalizedQuery = query.trim().toLowerCase()
  const matches = load.status === 'ready' ? load.components.filter(component => (
    !normalizedQuery || component.evidence.split('\n', 1)[0]?.toLowerCase().includes(normalizedQuery)
  )) : []
  const selected = matches.find(component => component.label === selectedLabel) ?? (normalizedQuery ? matches[0] : undefined)
  const fullLabel = zh ? '查看完整第三方声明' : 'Full third-party notices'

  function loadNotices() {
    setLoad({ status: 'loading' })
    void import('../../../resources/legal/reviewed/THIRD-PARTY-NOTICES.txt?raw').then(({ default: fullText }) => {
      setLoad({ status: 'ready', fullText, components: indexNotices(fullText) })
    }).catch(() => setLoad({ status: 'error' }))
  }

  return <details className="folderweave-about-disclosure" onToggle={event => {
    if (event.currentTarget.open && load.status === 'idle') loadNotices()
  }}>
    <summary>{zh ? '第三方许可与声明' : 'Third-party licenses and notices'}</summary>
    {load.status === 'loading' && <p role="status">{zh ? '正在读取随附的第三方声明…' : 'Loading bundled notices…'}</p>}
    {load.status === 'error' && <p role="alert">{zh ? '无法读取随附的第三方声明。请重新打开织档后再试。' : 'Bundled notices could not be loaded. Reopen FolderWeave to try again.'}</p>}
    {load.status === 'ready' && <div className="folderweave-about-notice-body">
      <p lang="en">{load.fullText.split(/\r?\n/, 1)[0]}</p>
      {load.components.length > 0 && <>
        <div className="folderweave-about-filters">
          <label className="folderweave-about-field">
            <span>{zh ? '搜索组件或许可证' : 'Search components or licenses'}</span>
            <input type="search" className="hub-input" value={query} onChange={event => {
              setQuery(event.currentTarget.value)
              setSelectedLabel('')
            }} />
          </label>
          <label className="folderweave-about-field">
            <span>{zh ? '组件' : 'Component'}</span>
            <select className="hub-input" disabled={matches.length === 0} value={selected?.label ?? ''}
              onChange={event => setSelectedLabel(event.currentTarget.value)}>
              <option value="" disabled>{zh ? '选择组件…' : 'Choose a component…'}</option>
              {matches.map(component => <option key={component.label} value={component.label}>{component.label}</option>)}
            </select>
          </label>
        </div>
        <p className="folderweave-about-match-count" role="status">{matches.length === 0
          ? (zh ? '没有匹配的组件' : 'No matching components')
          : (zh ? `${matches.length} 个组件` : `${matches.length} ${matches.length === 1 ? 'component' : 'components'}`)}</p>
        {selected && <LicenseText key={selected.label} label={zh ? '组件许可与声明' : 'Component license and notices'}
          text={[selected.evidence, ...selected.licenseTexts].join('\n\n')} />}
      </>}
      <details className="folderweave-about-full" onToggle={event => setFullOpen(event.currentTarget.open)}>
        <summary>{fullLabel}</summary>
        {fullOpen && <LicenseText label={fullLabel} text={load.fullText} />}
      </details>
    </div>}
  </details>
}

export function AboutSettings({ language, currentVersion, latestVersion, onOpenUpdates, onOpenDiagnostics }: {
  language: Language
  currentVersion: string
  latestVersion?: string | null
  onOpenUpdates: () => void
  onOpenDiagnostics: () => void
}) {
  const zh = language === 'zh'
  return <div className="hub-settings-section folderweave-about">
    <header className="folderweave-about-header">
      <img src={mark} width="48" height="48" alt="" />
      <div>
        <h2>{zh ? '关于织档' : 'About FolderWeave'}</h2>
        <p className="folderweave-about-version">{zh ? '版本' : 'Version'} {currentVersion}</p>
      </div>
      <button type="button" className="hub-btn" onClick={onOpenUpdates}>
        <RefreshCw size={14} aria-hidden="true" />
        {latestVersion
          ? (zh ? `有新版本 v${latestVersion}` : `Update v${latestVersion}`)
          : (zh ? '检查软件更新' : 'Check for Updates')}
      </button>
    </header>

    <section className="folderweave-about-group">
      <h3>{zh ? '本地数据与隐私' : 'Local data and privacy'}</h3>
      <p>{zh
        ? '文件和项目资料都在本地处理。织档无需注册账号，不收集遥测数据。默认的资料整理模式保留原件，对 Git 仓库只读取状态。'
        : 'Files and project data are processed locally. FolderWeave requires no account and collects no telemetry. The default organizing mode preserves original files and only reads Git status.'}</p>
    </section>

    <section className="folderweave-about-group">
      <h3>{zh ? '开源项目' : 'Open source'}</h3>
      <label className="folderweave-about-field folderweave-about-address">
        <span>{zh ? '项目地址' : 'Project address'}</span>
        <input className="hub-input" type="text" readOnly spellCheck={false} value={PROJECT_ADDRESS}
          onFocus={event => event.currentTarget.select()} />
      </label>
      <ProjectDisclosure label={zh ? '项目许可证 · Apache 2.0' : 'Project license · Apache 2.0'} text={projectLicense} />
      <ProjectDisclosure label={zh ? '项目声明' : 'Project notice'} text={projectNotice} />
      <ThirdPartyNotices language={language} />
    </section>

    <section className="folderweave-about-group">
      <h3>{zh ? '脱敏诊断' : 'Redacted diagnostics'}</h3>
      <p>{zh
        ? '查看预览引擎与索引状态，或导出隐藏路径、文件名、正文和凭据的诊断报告。'
        : 'Inspect preview engine and index health, or export a report that omits paths, filenames, document contents and credentials.'}</p>
      <button type="button" className="hub-btn" onClick={onOpenDiagnostics}>
        {zh ? '打开脱敏诊断' : 'Open redacted diagnostics'}
      </button>
    </section>
  </div>
}
