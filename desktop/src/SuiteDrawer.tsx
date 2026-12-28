import {
  lazy,
  Suspense,
  useEffect,
  useId,
  useRef,
  useState,
  type KeyboardEvent as ReactKeyboardEvent,
} from 'react'
import {
  ArrowLeft,
  BookOpen,
  ClipboardCheck,
  FolderOpen,
  Layers,
  Monitor,
  Package,
  Palette,
  PanelRight,
  ShieldCheck,
} from 'lucide-react'
import {
  DENSITY_MODES,
  THEME_IDS,
  type DensityMode,
  type ThemeChange,
  type ThemeId,
  type ThemePreferencesState,
} from './bridge/platform'
import './styles/suite-shell.css'

const PreviewShell = lazy(async () => ({
  default: (await import('./PreviewWorkspace')).PreviewShell,
}))
const PreviewSettingsPanel = lazy(async () => ({
  default: (await import('./PreviewWorkspace')).PreviewSettingsPanel,
}))
const UpgradePanel = lazy(async () => ({
  default: (await import('./PreviewWorkspace')).UpgradePanel,
}))
const SafetyCenter = lazy(async () => ({
  default: (await import('./SafetyCenter')).SafetyCenter,
}))
const ProPreviewStudio = lazy(async () => ({
  default: (await import('./ProPreviewStudio')).ProPreviewStudio,
}))
const WorkSuitePage = lazy(async () => ({
  default: (await import('./WorkSuitePage')).WorkSuitePage,
}))
const KnowledgeHubPage = lazy(async () => ({
  default: (await import('./KnowledgeHubPage')).KnowledgeHubPage,
}))
const DeliveryCryptoPage = lazy(async () => ({
  default: (await import('./DeliveryCryptoPage')).DeliveryCryptoPage,
}))
const PlatformSuitePage = lazy(async () => ({
  default: (await import('./PlatformSuitePage')).PlatformSuitePage,
}))

export type SuiteId =
  | 'preview'
  | 'safety'
  | 'proPreview'
  | 'work'
  | 'knowledge'
  | 'delivery'
  | 'platform'

export type SuiteCatalogEntry = {
  id: SuiteId
  zhLabel: string
  enLabel: string
  zhDesc: string
  enDesc: string
  keywords: readonly string[]
}

export const SUITE_CATALOG: readonly SuiteCatalogEntry[] = [
  {
    id: 'preview',
    zhLabel: '预览与组件',
    enLabel: 'Preview & Upgrade',
    zhDesc: '预览打开方式、隔离预览组件、缓存预算与项目升级',
    enDesc: 'Preview open behavior, isolated preview components, cache budget, and project upgrade',
    keywords: ['preview', 'component', 'cache', 'upgrade', '预览', '组件', '缓存', '升级'],
  },
  {
    id: 'safety',
    zhLabel: '安全与恢复',
    enLabel: 'Safety Center',
    zhDesc: '自动快照配额、项目体检、回收站历史与外发防泄守卫',
    enDesc: 'Snapshot quotas, project health checks, trash history, and output privacy guard',
    keywords: ['safety', 'snapshot', 'health', 'trash', 'history', 'guard', '安全', '快照', '体检', '回收站', '防泄'],
  },
  {
    id: 'proPreview',
    zhLabel: '专业阅览室',
    enLabel: 'Pro Preview',
    zhDesc: 'PDF/OFD 阅览、CAD 图层、跨格式批注跳转、离线 OCR 与对比转换',
    enDesc: 'PDF/OFD reader, CAD layers, cross-format annotations, offline OCR, diff and conversion',
    keywords: ['pro', 'pdf', 'ofd', 'cad', 'ocr', 'annotation', 'diff', '专业预览', '图纸', '批注', '对比'],
  },
  {
    id: 'work',
    zhLabel: '任务与审查',
    enLabel: 'Work Suite',
    zhDesc: '画布导出、模板脱敏、待办与进度、日历后台策略及审查整改',
    enDesc: 'Canvas export, sanitized templates, todos and progress, calendar policy, and review workflow',
    keywords: ['work', 'todo', 'task', 'calendar', 'review', 'template', '任务', '待办', '日历', '审查', '模板'],
  },
  {
    id: 'knowledge',
    zhLabel: '知识与资料',
    enLabel: 'Knowledge Hub',
    zhDesc: '资料库与规范效期、块级知识页历史、外部 Markdown 与整库导出',
    enDesc: 'Reference library validity, block knowledge pages, external Markdown, and bundle export',
    keywords: ['knowledge', 'library', 'standard', 'markdown', 'wiki', '知识库', '资料库', '规范', '文档'],
  },
  {
    id: 'delivery',
    zhLabel: '加密与交付',
    enLabel: 'Delivery & Crypto',
    zhDesc: '工作区加密锁定、异地备份、离线交换、交付核验与归档只读',
    enDesc: 'Workspace encryption lock, off-project backups, offline exchange, delivery preflight, and archive',
    keywords: ['delivery', 'crypto', 'encryption', 'lock', 'backup', 'archive', '加密', '锁定', '备份', '交付', '归档'],
  },
  {
    id: 'platform',
    zhLabel: '外观与平台',
    enLabel: 'Platform & Themes',
    zhDesc: '四套官方主题与密度、全局快捷键、右键菜单、脱敏诊断与离线升级包',
    enDesc: 'Four official themes and densities, global shortcuts, context menu, redacted diagnostics, offline upgrade',
    keywords: ['platform', 'theme', 'density', 'shortcut', 'diagnostics', 'settings', '主题', '外观', '密度', '快捷键', '诊断', '设置'],
  },
] as const

type SuiteCopy = {
  workspaceLabel: string
  back: string
  tablistLabel: string
  folderBound: string
  projectScope: string
  workspaceScope: string
  loading: string
  previewGuidance: string
  previewTabs: {
    shell: string
    settings: string
    upgrade: string
  }
  themeToolbar: {
    regionLabel: string
    themeLabel: string
    densityLabel: string
    followSystem: string
    highContrast: string
    reducedMotion: string
    themes: Record<ThemeId, string>
    densities: Record<DensityMode, string>
  }
}

const SUITE_COPY: Record<'zh' | 'en', SuiteCopy> = {
  zh: {
    workspaceLabel: '功能中心工作区',
    back: '返回工作台',
    tablistLabel: '功能模块切换',
    folderBound: '已绑定当前目录',
    projectScope: '已聚焦当前项目',
    workspaceScope: '工作空间级视图',
    loading: '正在加载模块…',
    previewGuidance:
      '当前未选中具体文件，可在此配置各格式预览打开策略、查看隔离预览组件与缓存预算，或检查项目升级方案。',
    previewTabs: {
      shell: '预览与打开策略',
      settings: '组件与缓存',
      upgrade: '项目升级',
    },
    themeToolbar: {
      regionLabel: '全局外观与无障碍快速切换',
      themeLabel: '主题',
      densityLabel: '密度',
      followSystem: '跟随系统深浅色',
      highContrast: '高对比度',
      reducedMotion: '减少动画',
      themes: {
        su_bai: '素白',
        mo_ye: '墨夜',
        zhi_mo: '纸墨',
        song_qing: '松青',
      },
      densities: {
        compact: '紧凑',
        comfortable: '标准',
        relaxed: '宽松',
      },
    },
  },
  en: {
    workspaceLabel: 'Suite workspace',
    back: 'Back to workbench',
    tablistLabel: 'Suite module navigation',
    folderBound: 'Active folder bound',
    projectScope: 'Active project scope',
    workspaceScope: 'Workspace-level view',
    loading: 'Loading module…',
    previewGuidance:
      'No file is currently selected. Configure per-format preview behaviors, inspect isolated preview components and cache budget, or review project upgrade plans here.',
    previewTabs: {
      shell: 'Preview & Open Policy',
      settings: 'Components & Cache',
      upgrade: 'Project Upgrade',
    },
    themeToolbar: {
      regionLabel: 'Global appearance and accessibility quick controls',
      themeLabel: 'Theme',
      densityLabel: 'Density',
      followSystem: 'Follow system',
      highContrast: 'High contrast',
      reducedMotion: 'Reduced motion',
      themes: {
        su_bai: 'Su Bai',
        mo_ye: 'Mo Ye',
        zhi_mo: 'Zhi Mo',
        song_qing: 'Song Qing',
      },
      densities: {
        compact: 'Compact',
        comfortable: 'Comfortable',
        relaxed: 'Relaxed',
      },
    },
  },
}

function suiteIcon(id: SuiteId) {
  switch (id) {
    case 'preview':
      return <PanelRight aria-hidden="true" />
    case 'safety':
      return <ShieldCheck aria-hidden="true" />
    case 'proPreview':
      return <Layers aria-hidden="true" />
    case 'work':
      return <ClipboardCheck aria-hidden="true" />
    case 'knowledge':
      return <BookOpen aria-hidden="true" />
    case 'delivery':
      return <Package aria-hidden="true" />
    case 'platform':
      return <Palette aria-hidden="true" />
  }
}

function isEditableTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false
  if (target.isContentEditable) return true
  const tag = target.tagName
  if (tag === 'TEXTAREA' || tag === 'SELECT') return true
  if (tag === 'INPUT') {
    const type = (target as HTMLInputElement).type.toLowerCase()
    return type !== 'button' && type !== 'submit' && type !== 'reset' && type !== 'checkbox' && type !== 'radio'
  }
  return false
}

export type ThemeToolbarProps = {
  language: 'zh' | 'en'
  themePrefs: ThemePreferencesState
  onThemeChange: ThemeChange
}

export function ThemeToolbar({ language, themePrefs, onThemeChange }: ThemeToolbarProps) {
  const t = SUITE_COPY[language].themeToolbar

  return (
    <div
      className="suite-theme-toolbar"
      role="region"
      aria-label={t.regionLabel}
      data-testid="suite-theme-toolbar"
    >
      <div className="suite-theme-group" role="group" aria-label={t.themeLabel}>
        <span className="suite-theme-label">{t.themeLabel}</span>
        {THEME_IDS.map((themeId) => (
          <button
            key={themeId}
            type="button"
            className="suite-pill-btn"
            data-quick-theme={themeId}
            aria-pressed={!themePrefs.followSystem && themePrefs.activeTheme === themeId}
            onClick={() => onThemeChange({ activeTheme: themeId, followSystem: false })}
          >
            {t.themes[themeId]}
          </button>
        ))}
      </div>

      <div className="suite-theme-group" role="group" aria-label={t.densityLabel}>
        <span className="suite-theme-label">{t.densityLabel}</span>
        {DENSITY_MODES.map((density) => (
          <button
            key={density}
            type="button"
            className="suite-pill-btn"
            data-quick-density={density}
            aria-pressed={themePrefs.density === density}
            onClick={() => onThemeChange({ density })}
          >
            {t.densities[density]}
          </button>
        ))}
      </div>

      <div className="suite-theme-group">
        <label className="suite-toggle-label">
          <input
            type="checkbox"
            checked={themePrefs.followSystem}
            onChange={(event) =>
              onThemeChange({ followSystem: event.target.checked })
            }
          />
          <span>{t.followSystem}</span>
        </label>

        <label className="suite-toggle-label">
          <input
            type="checkbox"
            checked={themePrefs.highContrast}
            onChange={(event) =>
              onThemeChange({ highContrast: event.target.checked })
            }
          />
          <span>{t.highContrast}</span>
        </label>

        <label className="suite-toggle-label">
          <input
            type="checkbox"
            checked={themePrefs.reducedMotion}
            onChange={(event) =>
              onThemeChange({ reducedMotion: event.target.checked })
            }
          />
          <span>{t.reducedMotion}</span>
        </label>
      </div>
    </div>
  )
}

export type SuiteWorkspaceProps = {
  activeSuite: SuiteId
  onSelectSuite: (id: SuiteId) => void
  onClose: () => void
  session: string
  cursor: string
  projectId?: string
  language: 'zh' | 'en'
  readOnly?: boolean
  currentVersion?: string
  themePrefs: ThemePreferencesState
  onThemeChange: ThemeChange
  onExpired?: () => void
}

type PreviewSubView = 'shell' | 'settings' | 'upgrade'

export function SuiteWorkspace({
  activeSuite,
  onSelectSuite,
  onClose,
  session,
  cursor,
  projectId,
  language,
  readOnly = false,
  currentVersion,
  themePrefs,
  onThemeChange,
  onExpired,
}: SuiteWorkspaceProps) {
  const t = SUITE_COPY[language]
  const idPrefix = useId()
  const tabRefs = useRef<Partial<Record<SuiteId, HTMLButtonElement | null>>>({})
  const [previewSubView, setPreviewSubView] = useState<PreviewSubView>('shell')
  const hasFolder = cursor.trim().length > 0
  const hasProject = Boolean(projectId?.trim())
  const scopeKind = hasFolder ? 'folder' : hasProject ? 'project' : 'workspace'
  const scopeLabel = hasFolder ? t.folderBound : hasProject ? t.projectScope : t.workspaceScope

  useEffect(() => {
    function handleWindowKeyDown(event: KeyboardEvent) {
      if (event.key !== 'Escape' || event.defaultPrevented || event.isComposing) return
      if (isEditableTarget(event.target)) return
      onClose()
    }
    window.addEventListener('keydown', handleWindowKeyDown)
    return () => {
      window.removeEventListener('keydown', handleWindowKeyDown)
    }
  }, [onClose])

  function handleTabKeyDown(event: ReactKeyboardEvent<HTMLButtonElement>, current: SuiteId) {
    const index = SUITE_CATALOG.findIndex((item) => item.id === current)
    if (index < 0) return

    let nextIndex: number | null = null
    if (event.key === 'ArrowRight') {
      nextIndex = (index + 1) % SUITE_CATALOG.length
    } else if (event.key === 'ArrowLeft') {
      nextIndex = (index - 1 + SUITE_CATALOG.length) % SUITE_CATALOG.length
    } else if (event.key === 'Home') {
      nextIndex = 0
    } else if (event.key === 'End') {
      nextIndex = SUITE_CATALOG.length - 1
    }

    if (nextIndex === null) return
    event.preventDefault()
    const nextEntry = SUITE_CATALOG[nextIndex]
    if (!nextEntry) return
    onSelectSuite(nextEntry.id)
    tabRefs.current[nextEntry.id]?.focus()
  }

  return (
    <section
      className="suite-workspace"
      aria-label={t.workspaceLabel}
      data-active-suite={activeSuite}
      data-testid="suite-workspace"
    >
      <div className="suite-topbar">
        <button
          type="button"
          className="suite-back-btn"
          onClick={onClose}
          data-testid="suite-back-btn"
        >
          <ArrowLeft aria-hidden="true" />
          <span>{t.back}</span>
        </button>

        <div className="suite-tablist" role="tablist" aria-label={t.tablistLabel}>
          {SUITE_CATALOG.map((entry) => {
            const selected = activeSuite === entry.id
            const label = language === 'zh' ? entry.zhLabel : entry.enLabel
            const desc = language === 'zh' ? entry.zhDesc : entry.enDesc
            return (
              <button
                key={entry.id}
                ref={(node) => {
                  tabRefs.current[entry.id] = node
                }}
                id={`${idPrefix}-suite-tab-${entry.id}`}
                type="button"
                role="tab"
                className="suite-tab"
                title={desc}
                aria-selected={selected}
                aria-controls={`${idPrefix}-suite-panel-${entry.id}`}
                tabIndex={selected ? 0 : -1}
                data-suite-id={entry.id}
                onClick={() => onSelectSuite(entry.id)}
                onKeyDown={(event) => handleTabKeyDown(event, entry.id)}
              >
                {suiteIcon(entry.id)}
                <span>{label}</span>
              </button>
            )
          })}
        </div>

        <span
          className="suite-scope-badge"
          data-scope={scopeKind}
          data-testid="suite-scope-badge"
        >
          {hasFolder ? <FolderOpen aria-hidden="true" /> : <Monitor aria-hidden="true" />}
          <span>{scopeLabel}</span>
        </span>
      </div>

      {activeSuite === 'platform' && (
        <ThemeToolbar
          language={language}
          themePrefs={themePrefs}
          onThemeChange={onThemeChange}
        />
      )}

      <div
        id={`${idPrefix}-suite-panel-${activeSuite}`}
        role="tabpanel"
        aria-labelledby={`${idPrefix}-suite-tab-${activeSuite}`}
        className="suite-body"
      >
        {activeSuite === 'preview' && (
          <div className="suite-guidance-banner" role="note" data-testid="preview-guidance-banner">
            <span className="suite-guidance-text">
              <PanelRight aria-hidden="true" />
              <span>{t.previewGuidance}</span>
            </span>
            <div className="suite-subnav" role="group" aria-label={t.previewTabs.shell}>
              <button
                type="button"
                className="suite-pill-btn"
                aria-pressed={previewSubView === 'shell'}
                onClick={() => setPreviewSubView('shell')}
              >
                {t.previewTabs.shell}
              </button>
              <button
                type="button"
                className="suite-pill-btn"
                aria-pressed={previewSubView === 'settings'}
                onClick={() => setPreviewSubView('settings')}
              >
                {t.previewTabs.settings}
              </button>
              <button
                type="button"
                className="suite-pill-btn"
                aria-pressed={previewSubView === 'upgrade'}
                onClick={() => setPreviewSubView('upgrade')}
              >
                {t.previewTabs.upgrade}
              </button>
            </div>
          </div>
        )}

        <Suspense
          fallback={
            <p className="suite-loading" role="status">
              {t.loading}
            </p>
          }
        >
          {activeSuite === 'preview' && (
            <>
              {previewSubView === 'shell' && (
                <PreviewShell
                  session={session}
                  cursor={cursor}
                  language={language}
                  readOnly={readOnly}
                  onClose={onClose}
                  onExpired={onExpired}
                />
              )}
              {previewSubView === 'settings' && (
                <PreviewSettingsPanel
                  session={session}
                  language={language}
                  readOnly={readOnly}
                  onExpired={onExpired}
                />
              )}
              {previewSubView === 'upgrade' && (
                <UpgradePanel
                  session={session}
                  cursor={cursor}
                  language={language}
                  readOnly={readOnly}
                  onExpired={onExpired}
                />
              )}
            </>
          )}

          {activeSuite === 'safety' && (
            <SafetyCenter
              session={session}
              cursor={cursor}
              projectId={projectId}
              language={language}
              readOnly={readOnly}
              onExpired={onExpired}
            />
          )}

          {activeSuite === 'proPreview' && (
            <ProPreviewStudio
              session={session}
              cursor={cursor}
              language={language}
              readOnly={readOnly}
              onExpired={onExpired}
            />
          )}

          {activeSuite === 'work' && (
            <WorkSuitePage
              session={session}
              cursor={cursor}
              language={language}
              readOnly={readOnly}
              onExpired={onExpired}
            />
          )}

          {activeSuite === 'knowledge' && (
            <KnowledgeHubPage
              session={session}
              cursor={cursor}
              language={language}
              readOnly={readOnly}
              onExpired={onExpired}
            />
          )}

          {activeSuite === 'delivery' && <DeliveryCryptoPage language={language} />}

          {activeSuite === 'platform' && (
            <PlatformSuitePage
              language={language}
              currentVersion={currentVersion}
              initialThemePreferences={themePrefs}
              onThemeChange={onThemeChange}
            />
          )}
        </Suspense>
      </div>
    </section>
  )
}
