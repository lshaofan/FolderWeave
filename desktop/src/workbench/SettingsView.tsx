import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import {
  AlertTriangle,
  Archive,
  ArrowDown,
  ArrowUp,
  CheckCircle2,
  Database,
  Download,
  Eye,
  FileArchive,
  FolderCog,
  FolderTree,
  HardDrive,
  Info,
  Lock,
  Palette,
  Plus,
  RefreshCw,
  RotateCcw,
  Shield,
  Sliders,
  Trash2,
  Upload,
} from 'lucide-react'
import { errorCode } from '../bridge/errors'
import { createDefaultHubState } from '../bridge/hub'
import type {
  HubFieldDisplay,
  HubFolderTemplate,
  HubPackageExportOptions,
  HubPackageExportReply,
  HubPackageImportReply,
  HubPrefs,
  HubStage,
  HubState,
} from '../bridge/hub'
import {
  DENSITY_MODES,
  THEME_IDS,
  createDefaultThemePreferences,
  type DensityMode,
  type ThemeChange,
  type ThemeId,
  type ThemePreferencesState,
} from '../bridge/platform'
import type { UpdateCheckResult } from '../bridge/updater'
import {
  loadClosePromptRemembered,
  saveClosePromptRemembered,
} from '../bridge/windowControl'
import { UpdaterPanel } from './UpdaterPanel'
import type { PreferenceUpdate } from './useWorkspacePreferences'
import type { ThemePersistence } from '../theme/useThemePreferences'

export type SettingsSection =
  | 'projectTypes'
  | 'projectStages'
  | 'projectDetails'
  | 'folderTemplates'
  | 'reviewStages'
  | 'sidebar'
  | 'todoTags'
  | 'appearance'
  | 'windowStartup'
  | 'fileDisplay'
  | 'library'
  | 'dataBackup'
  | 'importExport'
  | 'safetyPreview'
  | 'softwareUpdate'
  | 'diagnosticsAbout'

export type SettingsViewProps = {
  state: HubState
  session: string
  readOnly: boolean
  initialSection?: SettingsSection
  onSectionChange?: (section: SettingsSection) => void
  language: 'zh' | 'en'
  currentVersion: string
  availableUpdate?: UpdateCheckResult | null
  onUpdateResult?: (result: UpdateCheckResult | null) => void
  themePrefs: ThemePreferencesState
  onThemeChange: ThemeChange
  themePersistence?: ThemePersistence
  onSavePrefs: (update: PreferenceUpdate) => Promise<boolean>
  onCreateBackup: () => Promise<void>
  onRestoreBackup: (backupId: string) => Promise<void>
  onExportPackage: (options: HubPackageExportOptions) => Promise<HubPackageExportReply | null>
  onImportPackage: (passphrase?: string) => Promise<HubPackageImportReply | null>
  onImportLegacyProject: () => Promise<boolean>
  onOpenLegacySuite: (suite: 'preview' | 'safety' | 'proPreview' | 'delivery' | 'platform') => void
  onOpenSpaceFile: () => void
}

type NavGroup = {
  titleZh: string
  titleEn: string
  items: ReadonlyArray<{ id: SettingsSection; zh: string; en: string }>
}

const NAV_GROUPS: readonly NavGroup[] = [
  {
    titleZh: '项目',
    titleEn: 'Projects',
    items: [
      { id: 'projectTypes', zh: '项目类型', en: 'Project Types' },
      { id: 'projectStages', zh: '项目阶段', en: 'Project Stages' },
      { id: 'projectDetails', zh: '项目详情', en: 'Project Details' },
      { id: 'folderTemplates', zh: '文件夹模板', en: 'Folder Templates' },
      { id: 'reviewStages', zh: '审查阶段', en: 'Review Stages' },
    ],
  },
  {
    titleZh: '使用习惯',
    titleEn: 'Preferences',
    items: [
      { id: 'sidebar', zh: '侧边栏', en: 'Sidebar' },
      { id: 'todoTags', zh: '待办标签', en: 'Todo Tags' },
      { id: 'appearance', zh: '外观', en: 'Appearance' },
      { id: 'windowStartup', zh: '窗口与启动', en: 'Window & Startup' },
      { id: 'fileDisplay', zh: '文件显示', en: 'File Display' },
      { id: 'library', zh: '资料库', en: 'Library' },
    ],
  },
  {
    titleZh: '数据与安全',
    titleEn: 'Data & Safety',
    items: [
      { id: 'dataBackup', zh: '数据与备份', en: 'Data & Backup' },
      { id: 'importExport', zh: '导入 / 导出', en: 'Import / Export' },
      { id: 'safetyPreview', zh: '安全与预览', en: 'Safety & Preview' },
      { id: 'softwareUpdate', zh: '软件更新', en: 'Software Updates' },
      { id: 'diagnosticsAbout', zh: '脱敏诊断与关于', en: 'Diagnostics & About' },
    ],
  },
]

const DEFAULT_PROJECT_FIELDS: ReadonlyArray<{ key: string; defaultLabel: string; defaultLabelEn: string }> = [
  { key: 'department', defaultLabel: '所属部门', defaultLabelEn: 'Department' },
  { key: 'code', defaultLabel: '项目编号', defaultLabelEn: 'Project Code' },
  { key: 'projectType', defaultLabel: '项目类型', defaultLabelEn: 'Project Type' },
  { key: 'startDate', defaultLabel: '开始日期', defaultLabelEn: 'Start Date' },
  { key: 'dueDate', defaultLabel: '截止日期', defaultLabelEn: 'Due Date' },
  { key: 'members', defaultLabel: '参与人员', defaultLabelEn: 'Members' },
  { key: 'notes', defaultLabel: '项目备注', defaultLabelEn: 'Notes' },
]

const STAGE_COLOR_SWATCHES = ['#6366f1', '#3b82f6', '#0ea5e9', '#10b981', '#f59e0b', '#ef4444', '#8b5cf6', '#64748b']

const THEME_META: Record<ThemeId, { zh: string; en: string; shell: string; surface: string; accent: string }> = {
  su_bai: { zh: '素白', en: 'Su Bai', shell: '#f6f7f9', surface: '#ffffff', accent: '#4654c8' },
  mo_ye: { zh: '墨夜', en: 'Mo Ye', shell: '#191b20', surface: '#202329', accent: '#afb8ff' },
  zhi_mo: { zh: '纸墨', en: 'Zhi Mo', shell: '#f3eee4', surface: '#faf7f1', accent: '#7a4c28' },
  song_qing: { zh: '松青', en: 'Song Qing', shell: '#eef3f0', surface: '#f8fbf9', accent: '#226b5c' },
}

const DEFAULT_PREFS = createDefaultHubState().prefs

const DENSITY_META: Record<DensityMode, { zh: string; en: string; descZh: string; descEn: string }> = {
  compact: { zh: '紧凑', en: 'Compact', descZh: '较窄的行间距', descEn: 'Less space between rows' },
  comfortable: { zh: '标准', en: 'Standard', descZh: '默认行间距', descEn: 'Default row spacing' },
  relaxed: { zh: '宽松', en: 'Relaxed', descZh: '较宽的行间距', descEn: 'More space between rows' },
}

function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 B'
  const units = ['B', 'KB', 'MB', 'GB']
  let val = bytes
  let idx = 0
  while (val >= 1024 && idx < units.length - 1) {
    val /= 1024
    idx += 1
  }
  return `${idx === 0 ? Math.round(val) : val.toFixed(1)} ${units[idx]}`
}

function formatTime(ts: number): string {
  if (!ts) return ''
  const ms = ts < 1e12 ? ts * 1000 : ts
  const d = new Date(ms)
  const pad = (n: number) => String(n).padStart(2, '0')
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`
}

export const transferRestoreConflict: [string, string] = [
  '备份与文件操作记录冲突。请在项目画布的「文件操作记录」中继续未完成的操作，并从回收站恢复原件。若已解除关联，请先在原项目重新授权原目录。仍有冲突时，请改选兼容的备份，保留相关项目、目录授权和收件。',
  'Backup conflicts with file history. From the project canvas, open File history to resume pending operations and restore files from Trash. If unlinked, first reauthorize the original folder in its original project. If the conflict persists, choose a compatible backup that retains the projects, folder access and inbox items.',
]

function mapPackageError(err: unknown, zh: boolean): string {
  const code = errorCode(err)
  switch (code) {
    case 'TRANSFER_RESTORE_CONFLICT':
      return transferRestoreConflict[zh ? 0 : 1]
    case 'PACKAGE_VISIBILITY_CONFLICT':
      return zh
        ? '项目含内部或私密资料。请取消勾选「带上项目文件夹」，并选择新的空位置导出。'
        : 'The project has internal or private material. Uncheck Include project folders and choose a new empty location.'
    case 'PACKAGE_ALREADY_EXISTS':
      return zh ? '这里已有数据包。请选择它的上级目录，新包将单独保存。' : 'A package already exists here. Select its parent folder to save a separate copy.'
    case 'NOT_A_PACKAGE':
      return '这个文件夹不是织档数据包（里面没有「folderweave-package.json」），如需导入普通本地目录请先新建项目再关联文件夹'
    case 'PASSPHRASE_REQUIRED':
      return '这个织档数据包已加密，请先输入解密密码后再选择数据包。'
    case 'WRONG_PASSPHRASE':
      return '解密密码不正确，请核对后重试（忘记密码无法找回）。'
    case 'CORRUPTED_PACKAGE':
      return '数据包校验失败或文件不完整，已中止导入以保护现有数据。'
    case 'NOT_A_LEGACY_PROJECT':
      return '所选文件夹不是已有织档项目（未找到 .folderweave 目录），如需关联普通本地目录请先新建项目再关联文件夹。'
    default: {
      const msg = err instanceof Error ? err.message : typeof code === 'string' ? code : ''
      return msg ? `操作失败：${msg}` : '操作失败，请检查所选目录权限后重试。'
    }
  }
}

export function SettingsView({
  state,
  session: _session,
  readOnly,
  initialSection = 'projectTypes',
  onSectionChange,
  language,
  currentVersion,
  availableUpdate = null,
  onUpdateResult,
  themePrefs,
  onThemeChange,
  themePersistence,
  onSavePrefs,
  onCreateBackup,
  onRestoreBackup,
  onExportPackage,
  onImportPackage,
  onImportLegacyProject,
  onOpenLegacySuite,
  onOpenSpaceFile,
}: SettingsViewProps) {
  const zh = language === 'zh'
  const prefs = state.prefs

  const [section, setSection] = useState<SettingsSection>(initialSection)
  const [askOnClose, setAskOnClose] = useState<boolean>(() => !loadClosePromptRemembered())
  const sectionContent = useRef<HTMLElement>(null)

  useEffect(() => {
    setSection(initialSection)
  }, [initialSection])

  useLayoutEffect(() => {
    if (sectionContent.current) sectionContent.current.scrollTop = 0
  }, [section])

  useEffect(() => {
    const syncClosePref = () => setAskOnClose(!loadClosePromptRemembered())
    window.addEventListener('folderweave-close-pref-changed', syncClosePref)
    return () => window.removeEventListener('folderweave-close-pref-changed', syncClosePref)
  }, [])

  const selectSection = (next: SettingsSection) => {
    setSection(next)
    onSectionChange?.(next)
  }

  // Local input drafts for lists
  const [newProjectType, setNewProjectType] = useState('')
  const [newStageName, setNewStageName] = useState('')
  const [newStageColor, setNewStageColor] = useState('#3b82f6')
  const [newStageProgress, setNewStageProgress] = useState(50)
  const [newTemplateName, setNewTemplateName] = useState('')
  const [newTemplateFolders, setNewTemplateFolders] = useState('01 计划, 02 过程材料, 03 汇报, 04 总结')
  const [newReviewStage, setNewReviewStage] = useState('')
  const [newTodoTag, setNewTodoTag] = useState('')
  const [newCustomIgnore, setNewCustomIgnore] = useState('')

  // Backup state
  const [backupBusy, setBackupBusy] = useState(false)
  const [confirmRestoreId, setConfirmRestoreId] = useState<string | null>(null)
  const [backupNotice, setBackupNotice] = useState<string | null>(null)
  const [backupError, setBackupError] = useState<string | null>(null)

  // Import / Export state
  const [expKnowledgeAttachments, setExpKnowledgeAttachments] = useState(false)
  const [expLibraryFiles, setExpLibraryFiles] = useState(false)
  const [expKnowledgeHistory, setExpKnowledgeHistory] = useState(true)
  const [expProjectFolders, setExpProjectFolders] = useState(false)
  const [expPassphrase, setExpPassphrase] = useState('')
  const [expPassphraseConfirm, setExpPassphraseConfirm] = useState('')
  const [exportBusy, setExportBusy] = useState(false)
  const [exportResult, setExportResult] = useState<HubPackageExportReply | null>(null)
  const [exportError, setExportError] = useState<string | null>(null)

  const [impPassphrase, setImpPassphrase] = useState('')
  const [importBusy, setImportBusy] = useState(false)
  const [importResult, setImportResult] = useState<HubPackageImportReply | null>(null)
  const [legacyImportNotice, setLegacyImportNotice] = useState<string | null>(null)
  const [importError, setImportError] = useState<string | null>(null)

  const patchPrefs = (update: PreferenceUpdate) => readOnly ? Promise.resolve(false) : onSavePrefs(update)
  const updatePrefs = (patch: Partial<HubPrefs>) => patchPrefs(p => ({ ...p, ...patch }))

  // Project types handlers
  const handleAddProjectType = async () => {
    const name = newProjectType.trim()
    if (!name || readOnly) return
    const id = `type-${Date.now().toString(36)}`
    setNewProjectType('')
    await patchPrefs(p => ({ ...p, projectTypes: [...p.projectTypes, { id, name }] }))
  }

  const handleDeleteProjectType = async (id: string) => {
    if (readOnly || prefs.projectTypes.length <= 1) return
    await patchPrefs(p => ({ ...p, projectTypes: p.projectTypes.filter(t => t.id !== id) }))
  }

  // Project stages handlers
  const handleUpdateStage = async (id: string, patch: Partial<HubStage>) => {
    if (readOnly) return
    await patchPrefs(p => ({
      ...p,
      stages: p.stages.map(st => (st.id === id ? { ...st, ...patch } : st)),
    }))
  }

  const handleMoveStage = async (id: string, delta: -1 | 1) => {
    if (readOnly) return
    await patchPrefs(p => {
      const index = p.stages.findIndex(stage => stage.id === id)
      const target = index + delta
      if (index < 0 || target < 0 || target >= p.stages.length) return p
      const next = [...p.stages]
      const a = next[index]
      const b = next[target]
      if (!a || !b) return p
      next[index] = b
      next[target] = a
      return { ...p, stages: next }
    })
  }

  const handleAddStage = async () => {
    const name = newStageName.trim()
    if (!name || readOnly) return
    const stage: HubStage = {
      id: `stage-${Date.now().toString(36)}`,
      name,
      color: newStageColor,
      defaultProgress: Math.max(0, Math.min(100, newStageProgress)),
    }
    setNewStageName('')
    await patchPrefs(p => ({ ...p, stages: [...p.stages, stage] }))
  }

  const handleDeleteStage = async (id: string) => {
    if (readOnly || prefs.stages.length <= 1) return
    await patchPrefs(p => ({ ...p, stages: p.stages.filter(st => st.id !== id) }))
  }

  // Project detail field labels
  const getFieldConfig = (key: string, defaultLabel: string): HubFieldDisplay => {
    return prefs.fieldLabels[key] ?? { label: defaultLabel, visibility: 'always' }
  }

  const handleUpdateFieldConfig = async (key: string, defaultLabel: string, patch: Partial<HubFieldDisplay>) => {
    if (readOnly) return
    await patchPrefs(p => ({
      ...p,
      fieldLabels: { ...p.fieldLabels, [key]: { ...(p.fieldLabels[key] ?? { label: defaultLabel, visibility: 'always' }), ...patch } },
    }))
  }

  // Folder templates
  const handleAddFolderTemplate = async () => {
    const name = newTemplateName.trim()
    const folders = newTemplateFolders
      .split(/[,，/\n]+/)
      .map(s => s.trim())
      .filter(Boolean)
    if (!name || folders.length === 0 || readOnly) return
    const tpl: HubFolderTemplate = {
      id: `tpl-${Date.now().toString(36)}`,
      name,
      folders,
    }
    setNewTemplateName('')
    await patchPrefs(p => ({ ...p, folderTemplates: [...p.folderTemplates, tpl] }))
  }

  const handleDeleteFolderTemplate = async (id: string) => {
    if (readOnly) return
    await patchPrefs(p => ({
      ...p,
      folderTemplates: p.folderTemplates.filter(t => t.id !== id),
    }))
  }

  // Review stages
  const handleAddReviewStage = async () => {
    const name = newReviewStage.trim()
    if (!name || readOnly || prefs.reviewStages.includes(name)) return
    setNewReviewStage('')
    await patchPrefs(p => ({ ...p, reviewStages: [...p.reviewStages, name] }))
  }

  // Todo tags
  const handleAddTodoTag = async () => {
    const tag = newTodoTag.trim().replace(/^#/, '')
    if (!tag || readOnly || prefs.todoTags.includes(tag)) return
    setNewTodoTag('')
    await patchPrefs(p => ({ ...p, todoTags: [...p.todoTags, tag] }))
  }

  // Custom ignore rules
  const handleAddCustomIgnore = async () => {
    const rule = newCustomIgnore.trim()
    if (!rule || readOnly || prefs.fileDisplay.customRules.includes(rule)) return
    setNewCustomIgnore('')
    await patchPrefs(p => ({
      ...p,
      fileDisplay: { ...p.fileDisplay, customRules: [...p.fileDisplay.customRules, rule] },
    }))
  }

  // Backup actions
  const handleCreateBackupClick = async () => {
    if (readOnly || backupBusy) return
    setBackupBusy(true)
    setBackupNotice(null)
    setBackupError(null)
    try {
      await onCreateBackup()
      setBackupNotice(zh ? '已完成本地备份。' : 'Local backup created.')
    } catch (err) {
      const code = errorCode(err)
      if (code === 'READ_ONLY') {
        setBackupError(zh ? '当前处于只读模式，无法创建备份。' : 'Read-only mode prevents creating backups.')
      } else {
        setBackupError(zh ? '创建本地备份失败，请检查磁盘空间与权限后重试。' : 'Failed to create local backup.')
      }
    } finally {
      setBackupBusy(false)
    }
  }

  const handleRestoreBackupClick = async (backupId: string) => {
    if (readOnly || backupBusy) return
    setBackupBusy(true)
    setBackupNotice(null)
    setBackupError(null)
    try {
      await onRestoreBackup(backupId)
      setConfirmRestoreId(null)
      setBackupNotice(zh ? '已从所选备份恢复本地数据。' : 'Backup restored.')
    } catch (err) {
      const code = errorCode(err)
      if (code === 'READ_ONLY') {
        setBackupError(zh ? '当前处于只读模式，无法恢复备份。' : 'Read-only mode prevents restoring backups.')
      } else if (code === 'TRANSFER_RESTORE_CONFLICT') {
        setBackupError(transferRestoreConflict[zh ? 0 : 1])
      } else if (code === 'HANDOFF_BASE_MISMATCH' || code === 'HANDOFF_CHECKSUM') {
        setBackupError(zh
          ? '无法核实本机交接记录与备份，请改选本机可核实的备份。'
          : 'The local handoff records could not be verified against this backup. Choose another locally verifiable backup.')
      } else {
        setBackupError(zh ? '恢复本地备份失败，原数据未被覆盖。' : 'Failed to restore local backup.')
      }
    } finally {
      setBackupBusy(false)
    }
  }

  // Package Export & Import
  const handleExportClick = async () => {
    setExportError(null)
    setExportResult(null)
    if (expPassphrase && expPassphrase !== expPassphraseConfirm) {
      setExportError(zh ? '两次输入的导出密码不一致，请重新核对。' : 'Passphrases do not match.')
      return
    }
    setExportBusy(true)
    try {
      const reply = await onExportPackage({
        includeKnowledgeAttachments: expKnowledgeAttachments,
        includeLibraryFiles: expLibraryFiles,
        includeKnowledgeHistory: expKnowledgeHistory,
        includeProjectFolders: expProjectFolders,
        passphrase: expPassphrase.trim() || null,
      })
      if (reply) {
        setExportResult(reply)
      }
    } catch (err) {
      setExportError(mapPackageError(err, zh))
    } finally {
      setExportBusy(false)
    }
  }

  const handleImportClick = async () => {
    if (readOnly) return
    setImportError(null)
    setImportResult(null)
    setLegacyImportNotice(null)
    setImportBusy(true)
    try {
      const reply = await onImportPackage(impPassphrase.trim() || undefined)
      if (reply) {
        setImportResult(reply)
      }
    } catch (err) {
      setImportError(mapPackageError(err, zh))
    } finally {
      setImportBusy(false)
    }
  }

  const handleImportLegacyClick = async () => {
    if (readOnly) return
    setImportError(null)
    setLegacyImportNotice(null)
    setImportBusy(true)
    try {
      const ok = await onImportLegacyProject()
      if (ok) {
        setLegacyImportNotice(zh ? '已成功导入已有织档项目（.folderweave）并加入项目列表。' : 'Legacy project imported.')
      }
    } catch (err) {
      setImportError(mapPackageError(err, zh))
    } finally {
      setImportBusy(false)
    }
  }

  const renderSection = () => {
    switch (section) {
      case 'projectTypes':
        return (
          <div className="hub-settings-section" style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
            <div>
              <h2 style={{ margin: '0 0 4px', fontSize: 18 }}>{zh ? '项目类型' : 'Project Types'}</h2>
              <p style={{ margin: 0, fontSize: 13, color: 'var(--muted)' }}>
                {zh ? '按业务领域对项目归类，新建与筛选项目时可直接选用。' : 'Categorize projects by work type.'}
              </p>
            </div>
            <div className="hub-card" style={{ padding: 14, display: 'flex', flexDirection: 'column', gap: 8 }}>
              {prefs.projectTypes.map(pt => (
                <div
                  key={pt.id}
                  style={{
                    display: 'flex',
                    alignItems: 'center',
                    justifyContent: 'space-between',
                    padding: '6px 10px',
                    borderRadius: 6,
                    background: 'var(--shell)',
                  }}
                >
                  <span style={{ fontWeight: 500 }}>{pt.name}</span>
                  {!readOnly && prefs.projectTypes.length > 1 && (
                    <button
                      type="button"
                      className="hub-btn"
                      onClick={() => void handleDeleteProjectType(pt.id)}
                      style={{ padding: '3px 7px', color: 'var(--danger)' }}
                    >
                      <Trash2 size={13} />
                    </button>
                  )}
                </div>
              ))}
              {!readOnly && (
                <div style={{ display: 'flex', gap: 8, marginTop: 6 }}>
                  <input
                    className="hub-input"
                    value={newProjectType}
                    onChange={e => setNewProjectType(e.target.value)}
                    onKeyDown={e => {
                      if (e.key === 'Enter' && !e.nativeEvent.isComposing) void handleAddProjectType()
                    }}
                    placeholder={zh ? '输入新项目类型，如：施工图设计…' : 'New project type…'}
                    style={{ flex: 1 }}
                  />
                  <button
                    type="button"
                    className="hub-btn hub-btn-primary"
                    disabled={!newProjectType.trim()}
                    onClick={() => void handleAddProjectType()}
                  >
                    <Plus size={14} /> {zh ? '添加' : 'Add'}
                  </button>
                </div>
              )}
            </div>
          </div>
        )

      case 'projectStages':
        return (
          <div className="hub-settings-section" style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
            <div>
              <h2 style={{ margin: '0 0 4px', fontSize: 18 }}>{zh ? '项目阶段' : 'Project Stages'}</h2>
              <p style={{ margin: 0, fontSize: 13, color: 'var(--muted)' }}>
                {zh ? '项目状态与阶段独立设置。选择「按阶段」后，项目进度采用该阶段的默认值。' : 'Status is independent of stage. Stage-based progress uses the percentages below.'}
              </p>
            </div>

            <label className="hub-card" style={{ padding: 14, display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 12 }}>
              <div>
                <div style={{ fontWeight: 600, fontSize: 14 }}>{zh ? '旧项目按阶段计算进度' : 'Use stage progress for legacy projects'}</div>
                <div style={{ fontSize: 12, color: 'var(--muted)' }}>
                  {zh ? '仅适用于尚未指定进度方式的旧项目。新项目默认手动。' : 'Applies only to legacy projects without a progress mode. New projects default to manual.'}
                </div>
              </div>
              <input
                type="checkbox"
                disabled={readOnly}
                checked={prefs.autoStageProgress}
                onChange={e => void updatePrefs({ autoStageProgress: e.currentTarget.checked })}
              />
            </label>

            <div className="hub-card" style={{ padding: 14, display: 'flex', flexDirection: 'column', gap: 10 }}>
              {prefs.stages.map((st, idx) => (
                <div
                  key={st.id}
                  role="group"
                  aria-label={st.name}
                  style={{
                    display: 'flex',
                    alignItems: 'center',
                    gap: 8,
                    flexWrap: 'wrap',
                    padding: '8px 10px',
                    borderRadius: 8,
                    background: 'var(--shell)',
                  }}
                >
                  <input
                    type="color"
                    disabled={readOnly}
                    value={st.color}
                    onChange={e => void handleUpdateStage(st.id, { color: e.target.value })}
                    style={{ width: 28, height: 28, border: 'none', background: 'transparent', cursor: 'pointer' }}
                    aria-label={zh ? '阶段颜色' : 'Stage color'}
                  />
                  <input
                    className="hub-input"
                    aria-label={zh ? '阶段名称' : 'Stage name'}
                    disabled={readOnly}
                    value={st.name}
                    onChange={e => void handleUpdateStage(st.id, { name: e.target.value })}
                    style={{ flex: 1, minWidth: 120 }}
                  />
                  <div style={{ display: 'inline-flex', alignItems: 'center', gap: 4 }}>
                    <span style={{ fontSize: 12, color: 'var(--muted)' }}>{zh ? '默认进度' : 'Default'}</span>
                    <input
                      type="number"
                      className="hub-input"
                      aria-label={zh ? '默认进度' : 'Default progress'}
                      disabled={readOnly}
                      min={0}
                      max={100}
                      value={st.defaultProgress}
                      onChange={e =>
                        void handleUpdateStage(st.id, {
                          defaultProgress: Math.max(0, Math.min(100, Number(e.target.value) || 0)),
                        })
                      }
                      style={{ width: 64 }}
                    />
                    <span style={{ fontSize: 12 }}>%</span>
                  </div>
                  {!readOnly && (
                    <div style={{ display: 'inline-flex', gap: 4 }}>
                      <button
                        type="button"
                        className="hub-btn"
                        disabled={idx === 0}
                        onClick={() => void handleMoveStage(st.id, -1)}
                        style={{ padding: '4px 6px' }}
                        aria-label={zh ? '上移' : 'Move up'}
                      >
                        <ArrowUp size={13} />
                      </button>
                      <button
                        type="button"
                        className="hub-btn"
                        disabled={idx === prefs.stages.length - 1}
                        onClick={() => void handleMoveStage(st.id, 1)}
                        style={{ padding: '4px 6px' }}
                        aria-label={zh ? '下移' : 'Move down'}
                      >
                        <ArrowDown size={13} />
                      </button>
                      <button
                        type="button"
                        className="hub-btn"
                        disabled={prefs.stages.length <= 1}
                        onClick={() => void handleDeleteStage(st.id)}
                        style={{ padding: '4px 6px', color: 'var(--danger)' }}
                        aria-label={zh ? '删除阶段' : 'Delete stage'}
                      >
                        <Trash2 size={13} />
                      </button>
                    </div>
                  )}
                </div>
              ))}

              {!readOnly && (
                <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap', paddingTop: 6, borderTop: '1px solid var(--line)' }}>
                  <div style={{ display: 'flex', gap: 4 }}>
                    {STAGE_COLOR_SWATCHES.map(c => (
                      <button
                        key={c}
                        type="button"
                        onClick={() => setNewStageColor(c)}
                        style={{
                          width: 18,
                          height: 18,
                          borderRadius: '50%',
                          background: c,
                          border: newStageColor === c ? '2px solid var(--text)' : '1px solid transparent',
                          cursor: 'pointer',
                        }}
                        aria-label={c}
                      />
                    ))}
                  </div>
                  <input
                    className="hub-input"
                    value={newStageName}
                    onChange={e => setNewStageName(e.target.value)}
                    placeholder={zh ? '新阶段名称…' : 'New stage…'}
                    style={{ flex: 1, minWidth: 120 }}
                  />
                  <input
                    type="number"
                    className="hub-input"
                    aria-label={zh ? '新阶段默认进度' : 'New stage default progress'}
                    min={0}
                    max={100}
                    value={newStageProgress}
                    onChange={e => setNewStageProgress(Number(e.target.value) || 0)}
                    style={{ width: 64 }}
                  />
                  <button
                    type="button"
                    className="hub-btn hub-btn-primary"
                    disabled={!newStageName.trim()}
                    onClick={() => void handleAddStage()}
                  >
                    {zh ? '新增阶段' : 'Add Stage'}
                  </button>
                </div>
              )}
            </div>
          </div>
        )

      case 'projectDetails':
        return (
          <div className="hub-settings-section" style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
            <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 8 }}>
              <div>
                <h2 style={{ margin: '0 0 4px', fontSize: 18 }}>{zh ? '项目详情' : 'Project Details'}</h2>
                <p style={{ margin: 0, fontSize: 13, color: 'var(--muted)' }}>
                  {zh ? '按行业习惯自定义字段名称（如把「所属部门」改为「建设单位」或「委托方」）及显示策略。' : 'Customize field labels and visibility.'}
                </p>
              </div>
              {!readOnly && (
                <button
                  type="button"
                  className="hub-btn"
                  onClick={() => void patchPrefs(p => ({ ...p, fieldLabels: {} }))}
                  style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}
                >
                  <RotateCcw size={13} />
                  {zh ? '恢复默认字段显示' : 'Restore default field display'}
                </button>
              )}
            </div>

            <div className="hub-card" style={{ padding: 14, display: 'flex', flexDirection: 'column', gap: 10 }}>
              {DEFAULT_PROJECT_FIELDS.map(f => {
                const defaultLabel = zh ? f.defaultLabel : f.defaultLabelEn
                const cfg = getFieldConfig(f.key, defaultLabel)
                return (
                  <div key={f.key} className="hub-setting-field-config">
                    <span>{defaultLabel}</span>
                    <input
                      className="hub-input"
                      aria-label={zh ? `${defaultLabel}的显示名称` : `${defaultLabel} display name`}
                      disabled={readOnly}
                      value={cfg.label}
                      onChange={e =>
                        void handleUpdateFieldConfig(f.key, defaultLabel, { label: e.currentTarget.value })
                      }
                    />
                    <select
                      className="hub-input"
                      aria-label={zh ? `${defaultLabel}的显示方式` : `${defaultLabel} visibility`}
                      disabled={readOnly}
                      value={cfg.visibility}
                      onChange={e =>
                        void handleUpdateFieldConfig(f.key, defaultLabel, {
                          visibility: e.currentTarget.value as HubFieldDisplay['visibility'],
                        })
                      }
                    >
                      <option value="always">{zh ? '总是显示' : 'Always show'}</option>
                      <option value="nonEmpty">{zh ? '空着时不显示' : 'Hide when empty'}</option>
                      <option value="hidden">{zh ? '隐藏' : 'Hidden'}</option>
                    </select>
                  </div>
                )
              })}
            </div>
          </div>
        )

      case 'folderTemplates':
        return (
          <div className="hub-settings-section" style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
            <div>
              <h2 style={{ margin: '0 0 4px', fontSize: 18 }}>{zh ? '文件夹模板' : 'Folder Templates'}</h2>
              <p style={{ margin: 0, fontSize: 13, color: 'var(--muted)' }}>
                {zh ? '新建项目并一键生成目录时，可从以下预设目录结构快速创建子文件夹。' : 'Subfolder presets when creating new project folders.'}
              </p>
            </div>
            <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
              {prefs.folderTemplates.map(tpl => (
                <div
                  key={tpl.id}
                  className="hub-card"
                  style={{ padding: 12, display: 'flex', flexDirection: 'column', gap: 8 }}
                >
                  <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between' }}>
                    <strong style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}>
                      <FolderTree size={14} />
                      {tpl.name}
                    </strong>
                    {!readOnly && (
                      <button
                        type="button"
                        className="hub-btn"
                        aria-label={zh ? `删除模板「${tpl.name}」` : `Delete template “${tpl.name}”`}
                        onClick={() => void handleDeleteFolderTemplate(tpl.id)}
                        style={{ padding: '3px 7px', color: 'var(--danger)' }}
                      >
                        <Trash2 size={13} />
                      </button>
                    )}
                  </div>
                  <div style={{ display: 'flex', flexWrap: 'wrap', gap: 6 }}>
                    {tpl.folders.map(f => (
                      <span key={f} className="hub-pill">
                        {f}
                      </span>
                    ))}
                  </div>
                </div>
              ))}
            </div>
            {!readOnly && (
              <div className="hub-card" style={{ padding: 14, display: 'flex', flexDirection: 'column', gap: 8 }}>
                <strong style={{ fontSize: 13 }}>{zh ? '新增文件夹模板' : 'Add Folder Template'}</strong>
                <input
                  className="hub-input"
                  value={newTemplateName}
                  onChange={e => setNewTemplateName(e.target.value)}
                  placeholder={zh ? '模板名称，如：投标项目标准目录' : 'Template name'}
                />
                <input
                  className="hub-input"
                  value={newTemplateFolders}
                  onChange={e => setNewTemplateFolders(e.target.value)}
                  placeholder={zh ? '子文件夹（用逗号或 / 分隔），如：01 计划, 02 过程材料, 03 汇报, 04 总结' : 'Subfolders separated by commas'}
                />
                <button
                  type="button"
                  className="hub-btn hub-btn-primary"
                  disabled={!newTemplateName.trim()}
                  onClick={() => void handleAddFolderTemplate()}
                  style={{ alignSelf: 'flex-start' }}
                >
                  {zh ? '添加模板' : 'Add Template'}
                </button>
              </div>
            )}
          </div>
        )

      case 'reviewStages':
        return (
          <div className="hub-settings-section" style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
            <div>
              <h2 style={{ margin: '0 0 4px', fontSize: 18 }}>{zh ? '审查阶段' : 'Review Stages'}</h2>
              <p style={{ margin: 0, fontSize: 13, color: 'var(--muted)' }}>
                {zh ? '定义项目交付与图纸审查节点（如初审、复审、终审），用于在待办与日历中标记审查事项。' : 'Define review checkpoints for deliverables and calendar badges.'}
              </p>
            </div>
            <div className="hub-card" style={{ padding: 14, display: 'flex', flexDirection: 'column', gap: 10 }}>
              <div style={{ display: 'flex', flexWrap: 'wrap', gap: 8 }}>
                {prefs.reviewStages.map(stage => (
                  <span key={stage} className="hub-pill" style={{ display: 'inline-flex', alignItems: 'center', gap: 6, padding: '4px 10px' }}>
                    {stage}
                    {!readOnly && (
                      <button
                        type="button"
                        onClick={() =>
                          void patchPrefs(p => ({
                            ...p,
                            reviewStages: p.reviewStages.filter(s => s !== stage),
                          }))
                        }
                        style={{ border: 'none', background: 'transparent', color: 'var(--muted)', cursor: 'pointer', padding: 0 }}
                      >
                        ×
                      </button>
                    )}
                  </span>
                ))}
              </div>
              {!readOnly && (
                <div style={{ display: 'flex', gap: 8 }}>
                  <input
                    className="hub-input"
                    value={newReviewStage}
                    onChange={e => setNewReviewStage(e.target.value)}
                    onKeyDown={e => {
                      if (e.key === 'Enter' && !e.nativeEvent.isComposing) void handleAddReviewStage()
                    }}
                    placeholder={zh ? '添加审查阶段，如：施工图会审…' : 'Add review stage…'}
                    style={{ flex: 1 }}
                  />
                  <button
                    type="button"
                    className="hub-btn hub-btn-primary"
                    disabled={!newReviewStage.trim()}
                    onClick={() => void handleAddReviewStage()}
                  >
                    {zh ? '添加' : 'Add'}
                  </button>
                </div>
              )}
            </div>
          </div>
        )

      case 'sidebar':
        return (
          <div className="hub-settings-section" style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
            <div className="hub-settings-section-head">
              <div>
                <h2 style={{ margin: '0 0 4px', fontSize: 18 }}>{zh ? '侧边栏' : 'Sidebar'}</h2>
                <p style={{ margin: 0, fontSize: 13, color: 'var(--muted)' }}>
                  {zh ? '隐藏模块不会删除本地数据。' : 'Hidden modules keep their local data.'}
                </p>
              </div>
              {!readOnly && <button type="button" className="hub-btn" onClick={() => void patchPrefs(p => ({
                ...p,
                sidebarShowTodos: DEFAULT_PREFS.sidebarShowTodos,
                sidebarShowKnowledge: DEFAULT_PREFS.sidebarShowKnowledge,
                sidebarShowLibrary: DEFAULT_PREFS.sidebarShowLibrary,
              }))}>
                <RotateCcw size={13} /> {zh ? '恢复默认模块显示' : 'Restore default module visibility'}
              </button>}
            </div>
            <div className="hub-card" style={{ padding: 14, display: 'flex', flexDirection: 'column', gap: 12 }}>
              <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between' }}>
                <span>{zh ? '工作台 (总是显示)' : 'Workbench (Always shown)'}</span>
                <input type="checkbox" aria-label={zh ? '工作台 (总是显示)' : 'Workbench (Always shown)'} checked disabled />
              </div>
              <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between' }}>
                <span>{zh ? '项目 (总是显示)' : 'Projects (Always shown)'}</span>
                <input type="checkbox" aria-label={zh ? '项目 (总是显示)' : 'Projects (Always shown)'} checked disabled />
              </div>
              <label style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', cursor: readOnly ? 'default' : 'pointer' }}>
                <span>{zh ? '待办' : 'Todos'}</span>
                <input
                  type="checkbox"
                  disabled={readOnly}
                  checked={prefs.sidebarShowTodos}
                  onChange={e => void updatePrefs({ sidebarShowTodos: e.currentTarget.checked })}
                />
              </label>
              <label style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', cursor: readOnly ? 'default' : 'pointer' }}>
                <span>{zh ? '知识库' : 'Knowledge Base'}</span>
                <input
                  type="checkbox"
                  disabled={readOnly}
                  checked={prefs.sidebarShowKnowledge}
                  onChange={e => void updatePrefs({ sidebarShowKnowledge: e.currentTarget.checked })}
                />
              </label>
              <label style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', cursor: readOnly ? 'default' : 'pointer' }}>
                <span>{zh ? '资料库' : 'Resource Library'}</span>
                <input
                  type="checkbox"
                  disabled={readOnly}
                  checked={prefs.sidebarShowLibrary}
                  onChange={e => void updatePrefs({ sidebarShowLibrary: e.currentTarget.checked })}
                />
              </label>
              <hr style={{ border: 'none', borderTop: '1px solid var(--line)', margin: '2px 0' }} />
              <label style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', cursor: readOnly ? 'default' : 'pointer' }}>
                <div>
                  <div>{zh ? '显示节假日倒计时' : 'Show Holiday Countdown'}</div>
                  <div style={{ fontSize: 12, color: 'var(--muted)' }}>
                    {zh ? '使用 100% 离线日历表在工作台顶部展示距离下一法定节假日的天数。' : 'Offline statutory holiday countdown on Workbench.'}
                  </div>
                </div>
                <input
                  type="checkbox"
                  disabled={readOnly}
                  checked={prefs.showHolidayCountdown}
                  onChange={e => void updatePrefs({ showHolidayCountdown: e.currentTarget.checked })}
                />
              </label>
            </div>
          </div>
        )

      case 'todoTags':
        return (
          <div className="hub-settings-section" style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
            <div>
              <h2 style={{ margin: '0 0 4px', fontSize: 18 }}>{zh ? '待办标签' : 'Todo Tags'}</h2>
              <p style={{ margin: 0, fontSize: 13, color: 'var(--muted)' }}>
                {zh ? '预设常用待办标签，在添加和筛选待办时一键选用。' : 'Manage reusable tags for todos.'}
              </p>
            </div>
            <div className="hub-card" style={{ padding: 14, display: 'flex', flexDirection: 'column', gap: 10 }}>
              <div style={{ display: 'flex', flexWrap: 'wrap', gap: 8 }}>
                {prefs.todoTags.length === 0 ? (
                  <span style={{ fontSize: 13, color: 'var(--muted)' }}>
                    {zh ? '尚未预设标签，在下方添加。' : 'No preset tags yet.'}
                  </span>
                ) : (
                  prefs.todoTags.map(tag => (
                    <span key={tag} className="hub-pill" style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}>
                      #{tag}
                      {!readOnly && (
                        <button
                          type="button"
                          onClick={() =>
                            void patchPrefs(p => ({ ...p, todoTags: p.todoTags.filter(t => t !== tag) }))
                          }
                          style={{ border: 'none', background: 'transparent', color: 'var(--muted)', cursor: 'pointer', padding: 0 }}
                        >
                          ×
                        </button>
                      )}
                    </span>
                  ))
                )}
              </div>
              {!readOnly && (
                <div style={{ display: 'flex', gap: 8 }}>
                  <input
                    className="hub-input"
                    value={newTodoTag}
                    onChange={e => setNewTodoTag(e.target.value)}
                    onKeyDown={e => {
                      if (e.key === 'Enter' && !e.nativeEvent.isComposing) void handleAddTodoTag()
                    }}
                    placeholder={zh ? '输入新标签，如：加急 / 甲方确认…' : 'Add tag…'}
                    style={{ flex: 1 }}
                  />
                  <button
                    type="button"
                    className="hub-btn hub-btn-primary"
                    disabled={!newTodoTag.trim()}
                    onClick={() => void handleAddTodoTag()}
                  >
                    {zh ? '添加' : 'Add'}
                  </button>
                </div>
              )}
            </div>
          </div>
        )

      case 'appearance':
        return (
          <div className="hub-settings-section" style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
            <div className="hub-settings-section-head">
              <h2 style={{ margin: '0 0 4px', fontSize: 18, display: 'inline-flex', alignItems: 'center', gap: 8 }}>
                <Palette size={18} />
                {zh ? '外观' : 'Appearance'}
              </h2>
              <button type="button" className="hub-btn" onClick={() => {
                const { installedThemeName: _localOnly, ...defaults } = createDefaultThemePreferences()
                onThemeChange(defaults)
              }}>
                <RotateCcw size={13} /> {zh ? '恢复默认外观' : 'Restore default appearance'}
              </button>
            </div>

            {themePersistence?.status === 'readonly' && (
              <p style={{ margin: 0, fontSize: 13, color: 'var(--muted)' }} role="status">{zh ? '只读工作区的外观更改仅保存在本机。' : 'Appearance changes in this read-only workspace stay on this device.'}</p>
            )}
            {themePersistence?.status === 'saving' && (
              <p style={{ margin: 0, fontSize: 13, color: 'var(--muted)' }} role="status">{zh ? '正在保存外观…' : 'Saving appearance…'}</p>
            )}
            {(themePersistence?.status === 'pending' || themePersistence?.status === 'unverified') && (
              <div className="hub-alert-danger" role="status">
                <span>{themePersistence.status === 'pending'
                  ? (zh ? '外观更改待保存，请核对后重试。' : 'Appearance changes are pending. Review them and retry.')
                  : (zh ? '暂时无法核实工作区外观。' : 'Could not verify workspace appearance.')}</span>
                <button className="hub-btn" type="button" onClick={themePersistence.retry}>
                  {themePersistence.status === 'pending'
                    ? (zh ? '重试保存外观' : 'Retry saving appearance')
                    : (zh ? '重新读取外观' : 'Reload appearance')}
                </button>
              </div>
            )}

            <div className="hub-card" style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
              <label className="hub-setting-row" style={{ cursor: 'pointer', paddingTop: 0 }}>
                <div>
                  <div style={{ fontWeight: 600, fontSize: 13.5 }}>{zh ? '跟随系统深浅色' : 'Follow System Appearance'}</div>
                  <div style={{ fontSize: 12, color: 'var(--muted)', marginTop: 2 }}>
                    {zh ? '系统处于深色模式时自动切换为墨夜主题。' : 'Automatically switch to Mo Ye in dark mode.'}
                  </div>
                </div>
                <input
                  type="checkbox"
                  checked={themePrefs.followSystem}
                  onChange={e => onThemeChange({ followSystem: e.target.checked })}
                />
              </label>

              <div>
                <div style={{ fontSize: 13, fontWeight: 600, marginBottom: 10 }}>{zh ? '官方主题' : 'Official Themes'}</div>
                <div className="hub-theme-grid">
                  {THEME_IDS.map(tid => {
                    const meta = THEME_META[tid]
                    const active = !themePrefs.followSystem && themePrefs.activeTheme === tid
                    return (
                      <button
                        key={tid}
                        type="button"
                        aria-pressed={active}
                        className={`hub-theme-card${active ? ' hub-theme-card--active' : ''}`}
                        onClick={() => onThemeChange({ activeTheme: tid, followSystem: false })}
                      >
                        <div className="hub-theme-preview" style={{ background: meta.shell }}>
                          <div className="hub-theme-preview-rail" style={{ background: meta.shell }}>
                            <span style={{ height: 5, width: '75%', borderRadius: 99, background: meta.accent, opacity: 0.7 }} />
                            <span style={{ height: 4, width: '58%', borderRadius: 99, background: 'currentColor', opacity: 0.16 }} />
                            <span style={{ height: 4, width: '66%', borderRadius: 99, background: 'currentColor', opacity: 0.12 }} />
                          </div>
                          <div className="hub-theme-preview-main" style={{ background: meta.surface }}>
                            <span style={{ height: 5, width: '52%', borderRadius: 99, background: 'currentColor', opacity: 0.22 }} />
                            <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                              <span style={{ height: 4, width: '40%', borderRadius: 99, background: 'currentColor', opacity: 0.12 }} />
                              <span style={{ height: 10, width: 22, borderRadius: 4, background: meta.accent }} />
                            </div>
                          </div>
                        </div>
                        <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 6 }}>
                          <span style={{ fontWeight: 600, fontSize: 13 }}>{zh ? meta.zh : meta.en}</span>
                          {active && <CheckCircle2 size={14} style={{ color: 'var(--accent)', flexShrink: 0 }} />}
                        </div>
                      </button>
                    )
                  })}
                </div>
              </div>

              <div>
                <div style={{ fontSize: 13, fontWeight: 600, marginBottom: 10 }}>{zh ? '信息密度' : 'Density'}</div>
                <div className="hub-density-grid">
                  {DENSITY_MODES.map(mode => {
                    const meta = DENSITY_META[mode]
                    const active = themePrefs.density === mode
                    return (
                      <button
                        key={mode}
                        type="button"
                        aria-pressed={active}
                        onClick={() => onThemeChange({ density: mode })}
                        className={`hub-density-card${active ? ' hub-density-card--active' : ''}`}
                      >
                        <strong>{zh ? meta.zh : meta.en}</strong>
                        <span>{zh ? meta.descZh : meta.descEn}</span>
                      </button>
                    )
                  })}
                </div>
              </div>

              <div style={{ display: 'flex', flexDirection: 'column' }}>
                <label className="hub-setting-row" style={{ cursor: 'pointer' }}>
                  <span>{zh ? '高对比度边框与焦点环' : 'High Contrast'}</span>
                  <input
                    type="checkbox"
                    checked={themePrefs.highContrast}
                    onChange={e => onThemeChange({ highContrast: e.target.checked })}
                  />
                </label>

                <label className="hub-setting-row" style={{ cursor: 'pointer', paddingBottom: 0 }}>
                  <span>{zh ? '减弱动效' : 'Reduced Motion'}</span>
                  <input
                    type="checkbox"
                    checked={themePrefs.reducedMotion}
                    onChange={e => onThemeChange({ reducedMotion: e.target.checked })}
                  />
                </label>
              </div>
            </div>
          </div>
        )

      case 'windowStartup':
        return (
          <div className="hub-settings-section" style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
            <div>
              <h2 style={{ margin: '0 0 4px', fontSize: 18 }}>{zh ? '窗口与启动' : 'Window & Startup'}</h2>
              <p style={{ margin: 0, fontSize: 13, color: 'var(--muted)' }}>
                {zh ? '控制关闭主窗口与启动时的默认界面行为。' : 'Window close behavior and startup layout.'}
              </p>
            </div>
            <div className="hub-card" style={{ padding: 14, display: 'flex', flexDirection: 'column', gap: 12 }}>
              <div style={{ fontWeight: 600, fontSize: 13 }}>{zh ? '关闭主窗口时' : 'When closing main window'}</div>
              <label style={{ display: 'flex', alignItems: 'center', gap: 8, cursor: readOnly ? 'default' : 'pointer' }}>
                <input
                  type="radio"
                  name="closeBehavior"
                  disabled={readOnly}
                  checked={prefs.closeBehavior !== 'quit'}
                  onChange={() => void patchPrefs(p => ({ ...p, closeBehavior: 'hide' }))}
                />
                <span>{zh ? '最小化到系统托盘（推荐，后台运行）' : 'Minimize to system tray (Recommended)'}</span>
              </label>
              <label style={{ display: 'flex', alignItems: 'center', gap: 8, cursor: readOnly ? 'default' : 'pointer' }}>
                <input
                  type="radio"
                  name="closeBehavior"
                  disabled={readOnly}
                  checked={prefs.closeBehavior === 'quit'}
                  onChange={() => void patchPrefs(p => ({ ...p, closeBehavior: 'quit' }))}
                />
                <span>{zh ? '直接退出织档' : 'Quit application'}</span>
              </label>
              <label style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', cursor: 'pointer' }}>
                <span>{zh ? '每次关闭主窗口时询问' : 'Ask every time when closing main window'}</span>
                <input
                  type="checkbox"
                  checked={askOnClose}
                  onChange={e => {
                    const ask = e.target.checked
                    setAskOnClose(ask)
                    saveClosePromptRemembered(!ask)
                  }}
                />
              </label>
              <hr style={{ border: 'none', borderTop: '1px solid var(--line)', margin: '2px 0' }} />
              <label style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', cursor: readOnly ? 'default' : 'pointer' }}>
                <span>{zh ? '启动时默认折叠侧边栏' : 'Start with sidebar collapsed'}</span>
                <input
                  type="checkbox"
                  disabled={readOnly}
                  checked={prefs.sidebarCollapsed}
                  onChange={e => void updatePrefs({ sidebarCollapsed: e.currentTarget.checked })}
                />
              </label>
            </div>
          </div>
        )

      case 'fileDisplay':
        return (
          <div className="hub-settings-section" style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
            <div className="hub-settings-section-head">
              <div>
                <h2 style={{ margin: '0 0 4px', fontSize: 18 }}>{zh ? '文件显示' : 'File Display'}</h2>
                <p style={{ margin: 0, fontSize: 13, color: 'var(--muted)' }}>
                  {zh ? '忽略规则只影响目录浏览，磁盘文件会保留。' : 'Ignore rules hide files from folder views and keep them on disk.'}
                </p>
              </div>
              {!readOnly && <button type="button" className="hub-btn" onClick={() => void patchPrefs(p => ({
                ...p, fileDisplay: { ...DEFAULT_PREFS.fileDisplay, dropPolicy: p.fileDisplay.dropPolicy },
              }))}>
                <RotateCcw size={13} /> {zh ? '恢复默认忽略规则' : 'Restore default ignore rules'}
              </button>}
            </div>
            <div className="hub-card" style={{ padding: 14, display: 'flex', flexDirection: 'column', gap: 10 }}>
              <div style={{ fontWeight: 600, fontSize: 13 }}>{zh ? '预设忽略规则' : 'Preset Ignore Filters'}</div>
              {(
                [
                  ['hideCadBackup', zh ? 'CAD 备份与临时文件（.bak / .sv$ / .ac$）' : 'CAD backups & temp files'],
                  ['hideCadPlugins', zh ? 'CAD 程序与插件文件（.arx / .lsp / .fas）' : 'CAD plugins & scripts'],
                  ['hideOfficeTemp', zh ? 'Office 临时与备份文件（~$* / .tmp）' : 'Office temp & lock files'],
                  ['hideLogsCache', zh ? '日志与缓存（.log / temp / cache）' : 'Logs & OS caches'],
                ] as const
              ).map(([key, label]) => (
                <label
                  key={key}
                  style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', cursor: readOnly ? 'default' : 'pointer' }}
                >
                  <span style={{ fontSize: 13 }}>{label}</span>
                  <input
                    type="checkbox"
                    disabled={readOnly}
                    checked={prefs.fileDisplay[key]}
                    onChange={e => {
                      const checked = e.currentTarget.checked
                      void patchPrefs(p => ({
                        ...p,
                        fileDisplay: { ...p.fileDisplay, [key]: checked },
                      }))
                    }}
                  />
                </label>
              ))}

              <hr style={{ border: 'none', borderTop: '1px solid var(--line)', margin: '4px 0' }} />
              <div style={{ fontWeight: 600, fontSize: 13 }}>{zh ? '自定义忽略规则' : 'Custom Rules'}</div>
              <div style={{ display: 'flex', flexWrap: 'wrap', gap: 6 }}>
                {prefs.fileDisplay.customRules.length === 0 ? (
                  <span style={{ fontSize: 12, color: 'var(--muted)' }}>{zh ? '暂无自定义规则' : 'No custom rules'}</span>
                ) : (
                  prefs.fileDisplay.customRules.map(rule => (
                    <span key={rule} className="hub-pill" style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}>
                      {rule}
                      {!readOnly && (
                        <button
                          type="button"
                          aria-label={zh ? `移除规则 ${rule}` : `Remove rule ${rule}`}
                          onClick={() =>
                            void patchPrefs(p => ({
                              ...p,
                              fileDisplay: {
                                ...p.fileDisplay,
                                customRules: p.fileDisplay.customRules.filter(r => r !== rule),
                              },
                            }))
                          }
                          style={{ border: 'none', background: 'transparent', color: 'var(--muted)', cursor: 'pointer', padding: 0 }}
                        >
                          ×
                        </button>
                      )}
                    </span>
                  ))
                )}
              </div>
              {!readOnly && (
                <div style={{ display: 'flex', gap: 8 }}>
                  <input
                    className="hub-input"
                    aria-label={zh ? '自定义忽略规则' : 'Custom ignore rule'}
                    value={newCustomIgnore}
                    onChange={e => setNewCustomIgnore(e.target.value)}
                    onKeyDown={e => {
                      if (e.key === 'Enter' && !e.nativeEvent.isComposing) void handleAddCustomIgnore()
                    }}
                    placeholder={zh ? '输入扩展名或匹配模式，如 *.tmp 或 plot.log' : 'Pattern e.g. *.tmp'}
                    style={{ flex: 1 }}
                  />
                  <button
                    type="button"
                    className="hub-btn"
                    disabled={!newCustomIgnore.trim()}
                    onClick={() => void handleAddCustomIgnore()}
                  >
                    {zh ? '添加规则' : 'Add Rule'}
                  </button>
                </div>
              )}

              <hr style={{ border: 'none', borderTop: '1px solid var(--line)', margin: '4px 0' }} />
              <div style={{ fontWeight: 600, fontSize: 13 }}>{zh ? '放进项目文件夹时' : 'When dropping files into a project folder'}</div>
              <div style={{ display: 'flex', gap: 16, flexWrap: 'wrap' }}>
                {(
                  [
                    ['ask', zh ? '每次问' : 'Ask every time'],
                    ['copy', zh ? '复制' : 'Copy'],
                    ['move', zh ? '移动' : 'Move'],
                  ] as const
                ).map(([val, label]) => (
                  <label key={val} style={{ display: 'inline-flex', alignItems: 'center', gap: 6, cursor: readOnly ? 'default' : 'pointer' }}>
                    <input
                      type="radio"
                      name="dropPolicy"
                      disabled={readOnly}
                      checked={prefs.fileDisplay.dropPolicy === val}
                      onChange={() =>
                        void patchPrefs(p => ({
                          ...p,
                          fileDisplay: { ...p.fileDisplay, dropPolicy: val },
                        }))
                      }
                    />
                    <span>{label}</span>
                  </label>
                ))}
              </div>
            </div>
          </div>
        )

      case 'library':
        return (
          <div className="hub-settings-section" style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
            <div>
              <h2 style={{ margin: '0 0 4px', fontSize: 18 }}>{zh ? '资料库' : 'Resource Library Policy'}</h2>
              <p style={{ margin: 0, fontSize: 13, color: 'var(--muted)' }}>
                {zh ? '决定将文件添加到资料库时的默认存储策略。' : 'Choose how files added to the Library are stored.'}
              </p>
            </div>
            <div className="hub-card" style={{ padding: 14, display: 'flex', flexDirection: 'column', gap: 12 }}>
              <div style={{ fontWeight: 600, fontSize: 13 }}>{zh ? '放进资料库时' : 'When adding a file to Library'}</div>
              {(
                [
                  ['ask', zh ? '每次问（默认复制，原文件不动）' : 'Ask every time (default copy, original untouched)'],
                  ['copy', zh ? '直接复制一份' : 'Copy into Library'],
                  ['move', zh ? '移动（仅管理模式）' : 'Move (Managed mode only)'],
                ] as const
              ).map(([val, label]) => (
                <label key={val} style={{ display: 'flex', alignItems: 'center', gap: 8, cursor: readOnly ? 'default' : 'pointer' }}>
                  <input
                    type="radio"
                    name="libraryImportPolicy"
                    disabled={readOnly}
                    checked={prefs.libraryPolicy.importPolicy === val}
                    onChange={() =>
                      void patchPrefs(p => ({
                        ...p,
                        libraryPolicy: { ...p.libraryPolicy, importPolicy: val },
                      }))
                    }
                  />
                  <span>{label}</span>
                </label>
              ))}
              <div
                style={{
                  padding: '10px 12px',
                  borderRadius: 8,
                  background: 'var(--shell)',
                  fontSize: 12,
                  color: 'var(--muted)',
                  lineHeight: 1.6,
                }}
              >
                {zh
                  ? '说明：默认资料整理模式不会修改或移动你的原始文件；来自项目目录与局域网共享盘的文件保持「引用」方式，原件位置不变。'
                  : 'Project and shared-drive files stay referenced without altering originals.'}
              </div>
            </div>
          </div>
        )

      case 'dataBackup':
        return (
          <div className="hub-settings-section" style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
            <div>
              <h2 style={{ margin: '0 0 4px', fontSize: 18, display: 'inline-flex', alignItems: 'center', gap: 8 }}>
                <Database size={18} />
                {zh ? '数据与备份' : 'Data & Backup'}
              </h2>
              <p style={{ margin: 0, fontSize: 13, color: 'var(--muted)' }}>
                {zh ? '所有项目元数据、待办、知识库与资料索引均存储在你的本地磁盘，不上传任何云端服务器。' : 'All workspace data is stored strictly locally.'}
              </p>
            </div>

            {/* Storage stats */}
            <div className="hub-card" style={{ padding: 14, display: 'flex', flexDirection: 'column', gap: 10 }}>
              <div style={{ display: 'grid', gridTemplateColumns: 'repeat(4, minmax(0, 1fr))', gap: 10 }}>
                {(
                  [
                    [zh ? '管理数据' : 'Hub Data', formatBytes(state.storageStats.hubDataBytes)],
                    [zh ? '本地备份' : 'Local Backups', formatBytes(state.storageStats.backupsBytes)],
                    [zh ? '资料库' : 'Library', formatBytes(state.storageStats.libraryBytes)],
                    [zh ? '合计' : 'Total', formatBytes(state.storageStats.totalBytes)],
                  ] as const
                ).map(([label, val]) => (
                  <div key={label} style={{ padding: 10, borderRadius: 8, background: 'var(--shell)' }}>
                    <div style={{ fontSize: 11, color: 'var(--muted)' }}>{label}</div>
                    <div style={{ fontSize: 16, fontWeight: 700, marginTop: 4 }}>{val}</div>
                  </div>
                ))}
              </div>
              <div style={{ fontSize: 12, color: 'var(--muted)', display: 'flex', alignItems: 'center', gap: 6 }}>
                <HardDrive size={13} />
                <span>{zh ? '数据目录：' : 'Data Dir: '}</span>
                <code style={{ wordBreak: 'break-all' }}>{state.storageStats.dataDirDisplay || '—'}</code>
              </div>
            </div>

            {/* Auto backup toggle (defaults OFF) & manual backup */}
            <div className="hub-card" style={{ padding: 14, display: 'flex', flexDirection: 'column', gap: 12 }}>
              <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 12 }}>
                <div>
                  <div style={{ fontWeight: 600 }}>{zh ? '自动备份' : 'Auto Backup'}</div>
                  <div style={{ fontSize: 12, color: 'var(--muted)' }}>
                    {zh ? '默认关闭。开启后每天（UTC）首次打开可写工作台时备份，保留最近 7 份。' : 'Off by default. Keeps 7 daily backups, made on the first writable workspace visit each UTC day.'}
                  </div>
                </div>
                <input
                  type="checkbox"
                  disabled={readOnly}
                  aria-label={zh ? '自动备份' : 'Auto Backup'}
                  checked={prefs.autoBackupEnabled}
                  onChange={e => void updatePrefs({ autoBackupEnabled: e.currentTarget.checked })}
                />
              </div>

              <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
                <button
                  type="button"
                  className="hub-btn hub-btn-primary"
                  disabled={readOnly || backupBusy}
                  onClick={() => void handleCreateBackupClick()}
                  style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}
                >
                  <Archive size={14} />
                  {backupBusy ? (zh ? '备份中…' : 'Backing up…') : zh ? '立即备份' : 'Backup Now'}
                </button>
                {backupNotice && (
                  <span style={{ fontSize: 12, color: 'var(--success)' }}>{backupNotice}</span>
                )}
              </div>
              {backupError && (
                <div className="hub-alert-danger" role="alert">
                  <AlertTriangle size={15} style={{ flexShrink: 0, marginTop: 2 }} />
                  <span>{backupError}</span>
                </div>
              )}
            </div>

            {/* Backup list */}
            <div className="hub-card" style={{ padding: 14, display: 'flex', flexDirection: 'column', gap: 8 }}>
              <strong style={{ fontSize: 14 }}>
                {zh ? `本地备份记录 (${state.backups.length})` : `Local Backups (${state.backups.length})`}
              </strong>
              {state.backups.length === 0 ? (
                <div style={{ fontSize: 13, color: 'var(--muted)' }}>
                  {zh ? '还没有本地备份，可点击上方「立即备份」生成一份快照。' : 'No local backups yet.'}
                </div>
              ) : (
                state.backups.map(bk => (
                  <div
                    key={bk.id}
                    style={{
                      display: 'flex',
                      alignItems: 'center',
                      justifyContent: 'space-between',
                      gap: 10,
                      padding: '8px 10px',
                      borderRadius: 6,
                      background: 'var(--shell)',
                      flexWrap: 'wrap',
                    }}
                  >
                    <div>
                      <div style={{ fontWeight: 500, fontSize: 13 }}>{bk.filename}</div>
                      <div style={{ fontSize: 11, color: 'var(--muted)' }}>
                        {formatTime(bk.createdAt)} · {formatBytes(bk.sizeBytes)}
                      </div>
                    </div>
                    {!readOnly &&
                      (confirmRestoreId === bk.id ? (
                        <div style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}>
                          <span style={{ fontSize: 12, color: 'var(--warning)' }}>
                            {zh ? '确认覆盖当前数据？' : 'Overwrite current data?'}
                          </span>
                          <button
                            type="button"
                            className="hub-btn hub-btn-primary"
                            disabled={backupBusy}
                            onClick={() => void handleRestoreBackupClick(bk.id)}
                            style={{ fontSize: 12, padding: '3px 8px' }}
                          >
                            {zh ? '确认恢复' : 'Confirm'}
                          </button>
                          <button
                            type="button"
                            className="hub-btn"
                            onClick={() => setConfirmRestoreId(null)}
                            style={{ fontSize: 12, padding: '3px 8px' }}
                          >
                            {zh ? '取消' : 'Cancel'}
                          </button>
                        </div>
                      ) : (
                        <button
                          type="button"
                          className="hub-btn"
                          onClick={() => setConfirmRestoreId(bk.id)}
                          style={{ fontSize: 12 }}
                        >
                          {zh ? '恢复…' : 'Restore…'}
                        </button>
                      ))}
                  </div>
                ))
              )}
            </div>
          </div>
        )

      case 'importExport':
        return (
          <div className="hub-settings-section" style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
            <div>
              <h2 style={{ margin: '0 0 4px', fontSize: 18, display: 'inline-flex', alignItems: 'center', gap: 8 }}>
                <FileArchive size={18} />
                {zh ? '导入 / 导出' : 'Import / Export'}
              </h2>
              <p style={{ margin: 0, fontSize: 13, color: 'var(--muted)' }}>
                {zh ? '跨设备迁移或离线归档织档数据包，严格校验清单元数据，全程无联网。' : 'Migrate or archive strict local FolderWeave packages.'}
              </p>
            </div>

            {/* Export Section */}
            <div className="hub-card" style={{ padding: 16, display: 'flex', flexDirection: 'column', gap: 12 }}>
              <strong style={{ fontSize: 15, display: 'inline-flex', alignItems: 'center', gap: 6 }}>
                <Download size={15} />
                {zh ? '导出织档数据包' : 'Export FolderWeave Package'}
              </strong>

              <div style={{ display: 'flex', flexDirection: 'column', gap: 8, fontSize: 13 }}>
                <label style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                  <input type="checkbox" checked disabled />
                  <span>
                    <strong>{zh ? '织档基础数据' : 'Core FolderWeave Data'}</strong>
                    <span style={{ color: 'var(--muted)', marginLeft: 6, fontSize: 12 }}>
                      {zh ? '（必选：项目、待办、便签、知识库正文、资料库索引与偏好）' : '(Required)'}
                    </span>
                  </span>
                </label>

                <label style={{ display: 'flex', alignItems: 'center', gap: 8, cursor: 'pointer' }}>
                  <input
                    type="checkbox"
                    checked={expKnowledgeAttachments}
                    onChange={e => setExpKnowledgeAttachments(e.target.checked)}
                  />
                  <span>{zh ? '知识库里的图片和附件' : 'Knowledge attachments & images'}</span>
                </label>

                <label style={{ display: 'flex', alignItems: 'center', gap: 8, cursor: 'pointer' }}>
                  <input
                    type="checkbox"
                    checked={expLibraryFiles}
                    onChange={e => setExpLibraryFiles(e.target.checked)}
                  />
                  <span>{zh ? '资料库的文件（仅旧附件，不含目录导入的来源文件或自选托管副本）'
                    : 'Library files (legacy attachments only, excluding folder import sources and managed copies)'}</span>
                </label>

                <label style={{ display: 'flex', alignItems: 'center', gap: 8, cursor: 'pointer' }}>
                  <input
                    type="checkbox"
                    checked={expKnowledgeHistory}
                    onChange={e => setExpKnowledgeHistory(e.target.checked)}
                  />
                  <span>{zh ? '知识库的历史版本' : 'Knowledge version history'}</span>
                </label>

                <label style={{ display: 'flex', alignItems: 'center', gap: 8, cursor: 'pointer' }}>
                  <input
                    type="checkbox"
                    checked={expProjectFolders}
                    onChange={e => setExpProjectFolders(e.target.checked)}
                  />
                  <span>{zh ? '带上项目文件夹（免费开放）' : 'Include project folders (Free)'}</span>
                </label>
              </div>

              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 8 }}>
                <label style={{ display: 'flex', flexDirection: 'column', gap: 4, fontSize: 12 }}>
                  <span style={{ color: 'var(--muted)' }}>{zh ? '导出密码（可选）' : 'Export Passphrase (Optional)'}</span>
                  <input
                    type="password"
                    className="hub-input"
                    value={expPassphrase}
                    onChange={e => setExpPassphrase(e.target.value)}
                    placeholder={zh ? '留空则不加密' : 'Leave blank for unencrypted'}
                  />
                </label>
                <label style={{ display: 'flex', flexDirection: 'column', gap: 4, fontSize: 12 }}>
                  <span style={{ color: 'var(--muted)' }}>{zh ? '确认密码' : 'Confirm Passphrase'}</span>
                  <input
                    type="password"
                    className="hub-input"
                    value={expPassphraseConfirm}
                    onChange={e => setExpPassphraseConfirm(e.target.value)}
                    placeholder={zh ? '再次输入导出密码' : 'Re-enter passphrase'}
                  />
                </label>
              </div>

              <div
                style={{
                  padding: '8px 12px',
                  borderRadius: 6,
                  background: 'var(--shell)',
                  fontSize: 12,
                  color: 'var(--muted)',
                  display: 'flex',
                  alignItems: 'flex-start',
                  gap: 8,
                }}
              >
                <Lock size={14} style={{ flexShrink: 0, marginTop: 2 }} />
                <span>
                  {zh
                    ? '密码只保护织档结构化记录；附件、资料与项目原件原样复制不加密，忘记密码无法找回'
                    : 'Passphrase only protects structured records; attachments and originals are copied as-is. Forgotten passphrases cannot be recovered.'}
                </span>
              </div>

              {exportError && (
                <div className="hub-alert-danger" role="alert" style={{ padding: '10px 12px', borderRadius: 8, background: 'color-mix(in srgb, var(--danger) 12%, var(--surface))', border: '1px solid var(--danger)', color: 'var(--danger)', fontSize: 13 }}>
                  {exportError}
                </div>
              )}

              {exportResult && (
                <div
                  style={{
                    padding: '10px 12px',
                    borderRadius: 8,
                    background: 'color-mix(in srgb, var(--success) 10%, var(--surface))',
                    border: '1px solid var(--success)',
                    fontSize: 13,
                    display: 'flex',
                    flexDirection: 'column',
                    gap: 4,
                  }}
                >
                  <div style={{ display: 'flex', alignItems: 'center', gap: 6, fontWeight: 600, color: 'var(--success)' }}>
                    <CheckCircle2 size={15} />
                    {zh ? '数据包导出成功' : 'Package exported successfully'}
                  </div>
                  <div>{zh ? `位置：${exportResult.displayPath}` : `Path: ${exportResult.displayPath}`}</div>
                  <div style={{ fontSize: 12, color: 'var(--muted)' }}>
                    {zh
                      ? `项目 ${exportResult.counts.projects} · 待办 ${exportResult.counts.todos} · 便签 ${exportResult.counts.notes} · 知识库 ${exportResult.counts.knowledgePages} · 资料 ${exportResult.counts.libraryItems}`
                      : `Projects ${exportResult.counts.projects} · Todos ${exportResult.counts.todos} · Notes ${exportResult.counts.notes}`}
                    {' · '}
                    {exportResult.encrypted ? (zh ? '已加密' : 'Encrypted') : zh ? '明文 JSON' : 'Unencrypted'}
                    {' · SHA256: '}
                    <code>{exportResult.dataSha256.slice(0, 12)}…</code>
                  </div>
                </div>
              )}

              <div>
                <button
                  type="button"
                  className="hub-btn hub-btn-primary"
                  disabled={exportBusy}
                  onClick={() => void handleExportClick()}
                  style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}
                >
                  <Download size={14} />
                  {exportBusy ? (zh ? '正在导出…' : 'Exporting…') : zh ? '导出到…' : 'Export to…'}
                </button>
              </div>
            </div>

            {/* Import Section */}
            <div className="hub-card" style={{ padding: 16, display: 'flex', flexDirection: 'column', gap: 12 }}>
              <strong style={{ fontSize: 15, display: 'inline-flex', alignItems: 'center', gap: 6 }}>
                <Upload size={15} />
                {zh ? '导入织档数据包' : 'Import FolderWeave Package'}
              </strong>
              <div style={{ fontSize: 13, color: 'var(--muted)' }}>
                {zh
                  ? '导入前自动备份当前数据库，不清空原有内容，冲突留双份'
                  : 'Automatically backs up current data before import without clearing existing records; conflicts keep both copies.'}
              </div>

              <label style={{ display: 'flex', flexDirection: 'column', gap: 4, fontSize: 12, maxWidth: 320 }}>
                <span style={{ color: 'var(--muted)' }}>{zh ? '解密密码（如数据包已加密）' : 'Passphrase (if encrypted)'}</span>
                <input
                  type="password"
                  className="hub-input"
                  disabled={readOnly}
                  value={impPassphrase}
                  onChange={e => setImpPassphrase(e.target.value)}
                  placeholder={zh ? '未加密数据包可留空' : 'Optional'}
                />
              </label>

              {importError && (
                <div
                  className="hub-alert-danger"
                  role="alert"
                  style={{
                    padding: '12px 14px',
                    borderRadius: 8,
                    background: 'color-mix(in srgb, var(--danger) 12%, var(--surface))',
                    border: '1px solid var(--danger)',
                    color: 'var(--danger)',
                    fontSize: 13,
                    fontWeight: 500,
                    display: 'flex',
                    alignItems: 'flex-start',
                    gap: 8,
                    lineHeight: 1.5,
                  }}
                >
                  <AlertTriangle size={16} style={{ flexShrink: 0, marginTop: 2 }} />
                  <span>{importError}</span>
                </div>
              )}

              {importResult && (
                <div
                  style={{
                    padding: '10px 12px',
                    borderRadius: 8,
                    background: 'color-mix(in srgb, var(--success) 10%, var(--surface))',
                    border: '1px solid var(--success)',
                    fontSize: 13,
                  }}
                >
                  <div style={{ fontWeight: 600, color: 'var(--success)' }}>
                    {zh ? '数据包导入完成' : 'Package imported'}
                  </div>
                  <div style={{ fontSize: 12, color: 'var(--muted)', marginTop: 4 }}>
                    {zh
                      ? `已自动创建前置备份 (${importResult.backupId}) · 合并项目 ${importResult.counts.projects}、待办 ${importResult.counts.todos}、便签 ${importResult.counts.notes}、知识库 ${importResult.counts.knowledgePages}、资料 ${importResult.counts.libraryItems}`
                      : `Auto-backup ${importResult.backupId} created.`}
                  </div>
                </div>
              )}

              {legacyImportNotice && (
                <div style={{ padding: '10px 12px', borderRadius: 8, border: '1px solid var(--success)', color: 'var(--success)', fontSize: 13 }}>
                  {legacyImportNotice}
                </div>
              )}

              <div style={{ display: 'flex', alignItems: 'center', gap: 10, flexWrap: 'wrap' }}>
                <button
                  type="button"
                  className="hub-btn hub-btn-primary"
                  disabled={readOnly || importBusy}
                  onClick={() => void handleImportClick()}
                  style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}
                >
                  <Upload size={14} />
                  {importBusy ? (zh ? '导入中…' : 'Importing…') : zh ? '选择数据包…' : 'Choose Package…'}
                </button>

                <button
                  type="button"
                  className="hub-btn"
                  disabled={readOnly || importBusy}
                  onClick={() => void handleImportLegacyClick()}
                  style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}
                >
                  <FolderCog size={14} />
                  {zh ? '导入已有织档项目（.folderweave）…' : 'Import Existing Project (.folderweave)…'}
                </button>
              </div>
            </div>
          </div>
        )

      case 'safetyPreview':
        return (
          <div className="hub-settings-section" style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
            <div>
              <h2 style={{ margin: '0 0 4px', fontSize: 18, display: 'inline-flex', alignItems: 'center', gap: 8 }}>
                <Shield size={18} />
                {zh ? '安全与预览' : 'Safety & Preview'}
              </h2>
              <p style={{ margin: 0, fontSize: 13, color: 'var(--muted)' }}>
                {zh ? '直接进入织档内置的本地安全防护、专业格式阅览室与加密交付套件。' : 'Launch embedded FolderWeave safety, preview, and delivery modules.'}
              </p>
            </div>

            <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(260px, 1fr))', gap: 12 }}>
              {(
                [
                  {
                    icon: <Shield size={18} />,
                    title: zh ? '安全中心 · 快照 / 批量改名 / 体检 / 回收站 / 防泄' : 'Safety Center',
                    desc: zh ? '执行本地快照回滚、前置安全门禁改名、项目体检与防泄检查。' : 'Snapshots, guarded rename, health checks, and leak guard.',
                    action: () => onOpenLegacySuite('safety'),
                  },
                  {
                    icon: <Eye size={18} />,
                    title: zh ? '专业阅览室 · PDF/OFD/CAD/OCR/对比' : 'Pro Preview Studio',
                    desc: zh ? '离线审阅工程图纸、PDF/OFD 版式文档、本地 OCR 与版本差异对比。' : 'Offline CAD/PDF/OFD viewer, OCR, and visual diff.',
                    action: () => onOpenLegacySuite('proPreview'),
                  },
                  {
                    icon: <Lock size={18} />,
                    title: zh ? '加密锁定与异地备份交付' : 'Encrypted Lock & Delivery Backup',
                    desc: zh ? '为交付物加锁归档，生成带校验摘要的离线交付包与异地副本。' : 'Encrypted vaults and verified offline delivery packages.',
                    action: () => onOpenLegacySuite('delivery'),
                  },
                  {
                    icon: <Sliders size={18} />,
                    title: zh ? '预览组件与格式升级' : 'Preview Engines & Formats',
                    desc: zh ? '查看本地预览引擎就绪状态与离线格式扩展支持。' : 'Inspect local preview engine readiness.',
                    action: () => onOpenLegacySuite('preview'),
                  },
                  {
                    icon: <FolderTree size={18} />,
                    title: zh ? '工作区文件 (.fwspace)' : 'Workspace File (.fwspace)',
                    desc: zh ? '打开或管理便携式工作区配置文件。' : 'Open or manage portable .fwspace files.',
                    action: onOpenSpaceFile,
                  },
                ] as const
              ).map(card => (
                <div
                  key={card.title}
                  className="hub-card"
                  style={{ padding: 14, display: 'flex', flexDirection: 'column', gap: 8, justifyContent: 'space-between' }}
                >
                  <div style={{ display: 'flex', alignItems: 'flex-start', gap: 10 }}>
                    <span style={{ color: 'var(--accent)', marginTop: 2 }}>{card.icon}</span>
                    <div>
                      <div style={{ fontWeight: 600, fontSize: 14 }}>{card.title}</div>
                      <div style={{ fontSize: 12, color: 'var(--muted)', marginTop: 4, lineHeight: 1.5 }}>{card.desc}</div>
                    </div>
                  </div>
                  <button
                    type="button"
                    className="hub-btn"
                    onClick={card.action}
                    style={{ alignSelf: 'flex-start', fontSize: 12 }}
                  >
                    {zh ? '打开模块' : 'Open'}
                  </button>
                </div>
              ))}
            </div>
          </div>
        )

      case 'softwareUpdate':
        return (
          <div className="hub-settings-section" style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
            <div>
              <h2 style={{ margin: '0 0 4px', fontSize: 18, display: 'inline-flex', alignItems: 'center', gap: 8 }}>
                <RefreshCw size={18} />
                {zh ? '软件更新' : 'Software Updates'}
              </h2>
            </div>

            <UpdaterPanel
              language={language}
              currentVersion={currentVersion}
              detectedUpdate={availableUpdate}
              onUpdateResult={onUpdateResult}
            />
          </div>
        )

      case 'diagnosticsAbout':
        return (
          <div className="hub-settings-section" style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
            <div>
              <h2 style={{ margin: '0 0 4px', fontSize: 18, display: 'inline-flex', alignItems: 'center', gap: 8 }}>
                <Info size={18} />
                {zh ? '脱敏诊断与关于' : 'Diagnostics & About'}
              </h2>
            </div>

            <div className="hub-card" style={{ padding: 16, display: 'flex', flexDirection: 'column', gap: 12 }}>
              <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 10, flexWrap: 'wrap' }}>
                <div style={{ display: 'flex', alignItems: 'baseline', gap: 10 }}>
                  <strong style={{ fontSize: 18 }}>{zh ? '织档 FolderWeave' : 'FolderWeave'}</strong>
                  <span className="hub-badge">v{currentVersion}</span>
                </div>
                <button
                  type="button"
                  className="hub-btn"
                  onClick={() => selectSection('softwareUpdate')}
                  style={{ display: 'inline-flex', alignItems: 'center', gap: 6, fontSize: 12 }}
                >
                  <RefreshCw size={13} aria-hidden="true" />
                  {availableUpdate?.latestVersion
                    ? zh
                      ? `有新版本 v${availableUpdate.latestVersion}`
                      : `Update v${availableUpdate.latestVersion}`
                    : zh
                      ? '检查软件更新'
                      : 'Check for Updates'}
                </button>
              </div>

              <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(200px, 1fr))', gap: 8, fontSize: 12 }}>
                {(
                  [
                    zh ? '纯本地运行 · 零主动联网' : '100% Local · Zero Active Networking',
                    zh ? '零遥测 · 零账号绑定' : 'Zero Telemetry · No Account Required',
                    zh ? '零 Git 写入 · 只读观察仓库' : 'Zero Git Writes · Read-Only Git',
                    zh ? '默认资料整理不改动原件' : 'Default Organize Never Modifies Originals',
                  ] as const
                ).map(item => (
                  <div
                    key={item}
                    style={{
                      padding: '8px 10px',
                      borderRadius: 6,
                      background: 'var(--shell)',
                      display: 'flex',
                      alignItems: 'center',
                      gap: 6,
                    }}
                  >
                    <CheckCircle2 size={14} style={{ color: 'var(--success)', flexShrink: 0 }} />
                    <span>{item}</span>
                  </div>
                ))}
              </div>

              <div style={{ fontSize: 13, color: 'var(--muted)', lineHeight: 1.6 }}>
                {zh
                  ? '如需排查预览引擎、索引健康或导出已自动脱敏的诊断报告（默认隐藏路径、文件名、正文与凭据），可进入下方平台诊断中心。'
                  : 'Open the redacted diagnostics center to inspect runtime health and export sanitized reports.'}
              </div>

              <div>
                <button
                  type="button"
                  className="hub-btn hub-btn-primary"
                  onClick={() => onOpenLegacySuite('platform')}
                >
                  {zh ? '脱敏诊断与平台偏好' : 'Redacted Diagnostics & Platform Preferences'}
                </button>
              </div>
            </div>
          </div>
        )
    }
  }

  return (
    <div className="hub-settings-layout" style={{ height: '100%', minHeight: 0 }}>
      {/* Left Settings Navigation (3 groups) */}
      <nav className="hub-settings-nav" aria-label={zh ? '设置导航' : 'Settings navigation'}>
        <div className="hub-settings-nav-title">{zh ? '设置' : 'Settings'}</div>
        {NAV_GROUPS.map(group => (
          <div key={group.titleZh} className="hub-settings-nav-group">
            <div className="hub-settings-nav-label">{zh ? group.titleZh : group.titleEn}</div>
            {group.items.map(item => {
              const active = section === item.id
              const showUpdateBadge = item.id === 'softwareUpdate' && Boolean(availableUpdate?.latestVersion)
              return (
                <button
                  key={item.id}
                  type="button"
                  aria-current={active ? 'page' : undefined}
                  className={`hub-settings-nav-item${active ? ' hub-settings-nav-item--active' : ''}`}
                  onClick={() => selectSection(item.id)}
                >
                  <span>{zh ? item.zh : item.en}</span>
                  {showUpdateBadge && (
                    <span className="hub-badge hub-badge--accent" style={{ fontSize: 10, padding: '1px 6px' }}>
                      v{availableUpdate?.latestVersion}
                    </span>
                  )}
                </button>
              )
            })}
          </div>
        ))}
      </nav>

      {/* Right Settings Content */}
      <main className="hub-settings-content" ref={sectionContent}>
        {renderSection()}
      </main>
    </div>
  )
}

export default SettingsView
