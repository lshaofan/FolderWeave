import { useEffect, useState } from 'react'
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
  type DensityMode,
  type ThemeId,
  type ThemePreferencesState,
} from '../bridge/platform'
import type { UpdateCheckResult } from '../bridge/updater'
import {
  loadClosePromptRemembered,
  saveClosePromptRemembered,
} from '../bridge/windowControl'
import { UpdaterPanel } from './UpdaterPanel'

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
  onThemeChange: (next: ThemePreferencesState) => void
  onSavePrefs: (prefs: HubPrefs) => Promise<void>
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

const DENSITY_META: Record<DensityMode, { zh: string; en: string; descZh: string }> = {
  compact: { zh: '紧凑', en: 'Compact', descZh: '32px 行高，适合高密度信息' },
  comfortable: { zh: '标准', en: 'Standard', descZh: '38px 行高，默认平衡间距' },
  relaxed: { zh: '宽松', en: 'Relaxed', descZh: '44px 行高，舒展易读' },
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

function mapPackageError(err: unknown): string {
  const code = errorCode(err)
  switch (code) {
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

  useEffect(() => {
    setSection(initialSection)
  }, [initialSection])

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

  useEffect(() => {
    setSection(initialSection)
  }, [initialSection])

  const patchPrefs = async (updater: (current: HubPrefs) => HubPrefs) => {
    if (readOnly) return
    await onSavePrefs(updater(prefs))
  }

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
  const handleUpdateStage = async (index: number, patch: Partial<HubStage>) => {
    if (readOnly) return
    await patchPrefs(p => ({
      ...p,
      stages: p.stages.map((st, idx) => (idx === index ? { ...st, ...patch } : st)),
    }))
  }

  const handleMoveStage = async (index: number, delta: -1 | 1) => {
    if (readOnly) return
    const target = index + delta
    if (target < 0 || target >= prefs.stages.length) return
    await patchPrefs(p => {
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

  const handleUpdateFieldConfig = async (key: string, next: HubFieldDisplay) => {
    if (readOnly) return
    await patchPrefs(p => ({
      ...p,
      fieldLabels: { ...p.fieldLabels, [key]: next },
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
      setExportError(mapPackageError(err))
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
      setImportError(mapPackageError(err))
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
      setImportError(mapPackageError(err))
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
                {zh ? '自定义项目推进阶段、颜色标签与默认完成进度；末阶段将作为已完成依据。' : 'Configure project stages, colors, and default progress.'}
              </p>
            </div>

            <div className="hub-card" style={{ padding: 14, display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 12 }}>
              <div>
                <div style={{ fontWeight: 600, fontSize: 14 }}>{zh ? '切换阶段时自动更新进度' : 'Auto-update progress on stage change'}</div>
                <div style={{ fontSize: 12, color: 'var(--muted)' }}>
                  {zh ? '未手动覆盖进度时，切换阶段自动套用该阶段的默认进度百分比。' : 'Apply default progress when changing project stage.'}
                </div>
              </div>
              <input
                type="checkbox"
                disabled={readOnly}
                checked={prefs.autoStageProgress}
                onChange={e => void patchPrefs(p => ({ ...p, autoStageProgress: e.target.checked }))}
              />
            </div>

            <div className="hub-card" style={{ padding: 14, display: 'flex', flexDirection: 'column', gap: 10 }}>
              {prefs.stages.map((st, idx) => (
                <div
                  key={st.id}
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
                    onChange={e => void handleUpdateStage(idx, { color: e.target.value })}
                    style={{ width: 28, height: 28, border: 'none', background: 'transparent', cursor: 'pointer' }}
                    aria-label={zh ? '阶段颜色' : 'Stage color'}
                  />
                  <input
                    className="hub-input"
                    disabled={readOnly}
                    value={st.name}
                    onChange={e => void handleUpdateStage(idx, { name: e.target.value })}
                    style={{ flex: 1, minWidth: 120 }}
                  />
                  <div style={{ display: 'inline-flex', alignItems: 'center', gap: 4 }}>
                    <span style={{ fontSize: 12, color: 'var(--muted)' }}>{zh ? '默认进度' : 'Default'}</span>
                    <input
                      type="number"
                      className="hub-input"
                      disabled={readOnly}
                      min={0}
                      max={100}
                      value={st.defaultProgress}
                      onChange={e =>
                        void handleUpdateStage(idx, {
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
                        onClick={() => void handleMoveStage(idx, -1)}
                        style={{ padding: '4px 6px' }}
                        aria-label={zh ? '上移' : 'Move up'}
                      >
                        <ArrowUp size={13} />
                      </button>
                      <button
                        type="button"
                        className="hub-btn"
                        disabled={idx === prefs.stages.length - 1}
                        onClick={() => void handleMoveStage(idx, 1)}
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
                  {zh ? '全部恢复默认' : 'Reset All to Default'}
                </button>
              )}
            </div>

            <div className="hub-card" style={{ padding: 14, display: 'flex', flexDirection: 'column', gap: 10 }}>
              {DEFAULT_PROJECT_FIELDS.map(f => {
                const cfg = getFieldConfig(f.key, zh ? f.defaultLabel : f.defaultLabelEn)
                return (
                  <div
                    key={f.key}
                    style={{
                      display: 'grid',
                      gridTemplateColumns: '120px 1fr 160px',
                      alignItems: 'center',
                      gap: 10,
                    }}
                  >
                    <span style={{ fontSize: 12, color: 'var(--muted)' }}>{zh ? f.defaultLabel : f.defaultLabelEn}</span>
                    <input
                      className="hub-input"
                      disabled={readOnly}
                      value={cfg.label}
                      onChange={e =>
                        void handleUpdateFieldConfig(f.key, { ...cfg, label: e.target.value })
                      }
                    />
                    <select
                      className="hub-input"
                      disabled={readOnly}
                      value={cfg.visibility}
                      onChange={e =>
                        void handleUpdateFieldConfig(f.key, {
                          ...cfg,
                          visibility: e.target.value as HubFieldDisplay['visibility'],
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
            <div>
              <h2 style={{ margin: '0 0 4px', fontSize: 18 }}>{zh ? '侧边栏' : 'Sidebar'}</h2>
              <p style={{ margin: 0, fontSize: 13, color: 'var(--muted)' }}>
                {zh ? '选择左侧主导航栏显示的模块；隐藏模块不会删除其中的本地数据。' : 'Choose visible modules in the sidebar.'}
              </p>
            </div>
            <div className="hub-card" style={{ padding: 14, display: 'flex', flexDirection: 'column', gap: 12 }}>
              <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between' }}>
                <span>{zh ? '工作台 (总是显示)' : 'Workbench (Always shown)'}</span>
                <input type="checkbox" checked disabled />
              </div>
              <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between' }}>
                <span>{zh ? '项目 (总是显示)' : 'Projects (Always shown)'}</span>
                <input type="checkbox" checked disabled />
              </div>
              <label style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', cursor: readOnly ? 'default' : 'pointer' }}>
                <span>{zh ? '待办' : 'Todos'}</span>
                <input
                  type="checkbox"
                  disabled={readOnly}
                  checked={prefs.sidebarShowTodos}
                  onChange={e => void patchPrefs(p => ({ ...p, sidebarShowTodos: e.target.checked }))}
                />
              </label>
              <label style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', cursor: readOnly ? 'default' : 'pointer' }}>
                <span>{zh ? '知识库' : 'Knowledge Base'}</span>
                <input
                  type="checkbox"
                  disabled={readOnly}
                  checked={prefs.sidebarShowKnowledge}
                  onChange={e => void patchPrefs(p => ({ ...p, sidebarShowKnowledge: e.target.checked }))}
                />
              </label>
              <label style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', cursor: readOnly ? 'default' : 'pointer' }}>
                <span>{zh ? '资料库' : 'Resource Library'}</span>
                <input
                  type="checkbox"
                  disabled={readOnly}
                  checked={prefs.sidebarShowLibrary}
                  onChange={e => void patchPrefs(p => ({ ...p, sidebarShowLibrary: e.target.checked }))}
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
                  onChange={e => void patchPrefs(p => ({ ...p, showHolidayCountdown: e.target.checked }))}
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
            <div>
              <h2 style={{ margin: '0 0 4px', fontSize: 18, display: 'inline-flex', alignItems: 'center', gap: 8 }}>
                <Palette size={18} />
                {zh ? '外观' : 'Appearance'}
              </h2>
              <p style={{ margin: 0, fontSize: 13, color: 'var(--muted)' }}>
                {zh ? '四套官方高对比度主题与三档界面密度，全部纯本地渲染。' : '4 official themes and 3 density modes.'}
              </p>
            </div>

            <div className="hub-card" style={{ padding: 14, display: 'flex', flexDirection: 'column', gap: 14 }}>
              <label style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', cursor: 'pointer' }}>
                <div>
                  <div style={{ fontWeight: 600 }}>{zh ? '跟随系统深浅色' : 'Follow System Appearance'}</div>
                  <div style={{ fontSize: 12, color: 'var(--muted)' }}>
                    {zh ? '系统处于深色模式时自动切换为墨夜主题。' : 'Automatically switch to Mo Ye in dark mode.'}
                  </div>
                </div>
                <input
                  type="checkbox"
                  checked={themePrefs.followSystem}
                  onChange={e => onThemeChange({ ...themePrefs, followSystem: e.target.checked })}
                />
              </label>

              <div>
                <div style={{ fontSize: 13, fontWeight: 600, marginBottom: 8 }}>{zh ? '官方主题' : 'Official Themes'}</div>
                <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(140px, 1fr))', gap: 10 }}>
                  {THEME_IDS.map(tid => {
                    const meta = THEME_META[tid]
                    const active = themePrefs.activeTheme === tid
                    return (
                      <button
                        key={tid}
                        type="button"
                        onClick={() => onThemeChange({ ...themePrefs, activeTheme: tid, followSystem: false })}
                        style={{
                          padding: 10,
                          borderRadius: 8,
                          border: `2px solid ${active ? 'var(--accent)' : 'var(--line)'}`,
                          background: 'var(--surface)',
                          color: 'var(--text)',
                          cursor: 'pointer',
                          textAlign: 'left',
                          display: 'flex',
                          flexDirection: 'column',
                          gap: 8,
                        }}
                      >
                        <div
                          style={{
                            height: 36,
                            borderRadius: 6,
                            background: meta.shell,
                            border: '1px solid var(--line)',
                            display: 'flex',
                            alignItems: 'center',
                            justifyContent: 'space-between',
                            padding: '0 8px',
                          }}
                        >
                          <span style={{ width: 22, height: 14, borderRadius: 3, background: meta.surface, display: 'inline-block' }} />
                          <span style={{ width: 14, height: 14, borderRadius: '50%', background: meta.accent, display: 'inline-block' }} />
                        </div>
                        <div style={{ fontWeight: 600, fontSize: 13 }}>
                          {zh ? meta.zh : meta.en} <span style={{ fontSize: 11, color: 'var(--muted)', fontWeight: 400 }}>{tid}</span>
                        </div>
                      </button>
                    )
                  })}
                </div>
              </div>

              <div>
                <div style={{ fontSize: 13, fontWeight: 600, marginBottom: 8 }}>{zh ? '信息密度' : 'Density'}</div>
                <div style={{ display: 'grid', gridTemplateColumns: 'repeat(3, minmax(0, 1fr))', gap: 8 }}>
                  {DENSITY_MODES.map(mode => {
                    const meta = DENSITY_META[mode]
                    const active = themePrefs.density === mode
                    return (
                      <button
                        key={mode}
                        type="button"
                        onClick={() => onThemeChange({ ...themePrefs, density: mode })}
                        className="hub-btn"
                        style={{
                          padding: 10,
                          textAlign: 'left',
                          borderColor: active ? 'var(--accent)' : 'var(--line)',
                          background: active ? 'var(--selected)' : 'var(--surface)',
                        }}
                      >
                        <div style={{ fontWeight: 600, fontSize: 13 }}>{zh ? meta.zh : meta.en}</div>
                        <div style={{ fontSize: 11, color: 'var(--muted)', marginTop: 2 }}>{meta.descZh}</div>
                      </button>
                    )
                  })}
                </div>
              </div>

              <label style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', cursor: 'pointer' }}>
                <span>{zh ? '高对比度边框与焦点环' : 'High Contrast'}</span>
                <input
                  type="checkbox"
                  checked={themePrefs.highContrast}
                  onChange={e => onThemeChange({ ...themePrefs, highContrast: e.target.checked })}
                />
              </label>

              <label style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', cursor: 'pointer' }}>
                <span>{zh ? '减弱动效' : 'Reduced Motion'}</span>
                <input
                  type="checkbox"
                  checked={themePrefs.reducedMotion}
                  onChange={e => onThemeChange({ ...themePrefs, reducedMotion: e.target.checked })}
                />
              </label>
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
                  onChange={e => void patchPrefs(p => ({ ...p, sidebarCollapsed: e.target.checked }))}
                />
              </label>
            </div>
          </div>
        )

      case 'fileDisplay':
        return (
          <div className="hub-settings-section" style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
            <div>
              <h2 style={{ margin: '0 0 4px', fontSize: 18 }}>{zh ? '文件显示' : 'File Display'}</h2>
              <p style={{ margin: 0, fontSize: 13, color: 'var(--muted)' }}>
                {zh ? '在浏览项目目录时隐藏临时、备份与缓存杂项文件（只影响视图显示，绝不删除磁盘文件）。' : 'Hide temporary and cache files in folder views without deleting anything.'}
              </p>
            </div>
            <div className="hub-card" style={{ padding: 14, display: 'flex', flexDirection: 'column', gap: 10 }}>
              <div style={{ fontWeight: 600, fontSize: 13 }}>{zh ? '预设忽略规则' : 'Preset Ignore Filters'}</div>
              {(
                [
                  ['hideCadBackup', zh ? 'CAD 备份与临时文件（.bak / .sv$ / .dwl）' : 'CAD backups & temp files'],
                  ['hideCadPlugins', zh ? 'CAD 程序与插件文件（.arx / .lsp / .fas）' : 'CAD plugins & scripts'],
                  ['hideOfficeTemp', zh ? 'Office 临时与备份文件（~$* / .tmp）' : 'Office temp & lock files'],
                  ['hideLogsCache', zh ? '日志与缓存（.log / .DS_Store / Thumbs.db）' : 'Logs & OS caches'],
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
                    onChange={e =>
                      void patchPrefs(p => ({
                        ...p,
                        fileDisplay: { ...p.fileDisplay, [key]: e.target.checked },
                      }))
                    }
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
                    {zh ? '默认关闭，开启后每日备份一次、留最近 7 份' : 'Off by default. When enabled, backs up daily and keeps the latest 7 copies.'}
                  </div>
                </div>
                <input
                  type="checkbox"
                  disabled={readOnly}
                  checked={prefs.autoBackupEnabled}
                  onChange={e => void patchPrefs(p => ({ ...p, autoBackupEnabled: e.target.checked }))}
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
                  <span>{zh ? '资料库的文件' : 'Resource library files'}</span>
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
    <div className="hub-page hub-split hub-settings-layout" style={{ gap: 14, height: '100%', minHeight: 0 }}>
      {/* Left Settings Navigation (3 groups) */}
      <nav
        className="hub-split-nav hub-settings-nav hub-card"
        aria-label={zh ? '设置导航' : 'Settings navigation'}
        style={{
          padding: 12,
          display: 'flex',
          flexDirection: 'column',
          gap: 14,
          overflowY: 'auto',
        }}
      >
        <div style={{ fontSize: 16, fontWeight: 700, padding: '0 6px' }}>{zh ? '设置' : 'Settings'}</div>
        {NAV_GROUPS.map(group => (
          <div key={group.titleZh} style={{ display: 'flex', flexDirection: 'column', gap: 3 }}>
            <div
              style={{
                fontSize: 11,
                fontWeight: 700,
                color: 'var(--muted)',
                padding: '2px 8px',
                textTransform: 'uppercase',
                letterSpacing: '0.03em',
              }}
            >
              {zh ? group.titleZh : group.titleEn}
            </div>
            {group.items.map(item => {
              const active = section === item.id
              const showUpdateBadge = item.id === 'softwareUpdate' && Boolean(availableUpdate?.latestVersion)
              return (
                <button
                  key={item.id}
                  type="button"
                  className="hub-btn"
                  onClick={() => selectSection(item.id)}
                  style={{
                    justifyContent: 'space-between',
                    textAlign: 'left',
                    padding: '6px 10px',
                    fontSize: 13,
                    background: active ? 'var(--selected)' : 'transparent',
                    color: active ? 'var(--accent)' : 'var(--text)',
                    borderColor: 'transparent',
                    fontWeight: active ? 600 : 400,
                  }}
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
      <main
        className="hub-settings-content"
        style={{
          flex: 1,
          minWidth: 0,
          overflowY: 'auto',
          paddingRight: 4,
          maxWidth: 820,
        }}
      >
        {renderSection()}
      </main>
    </div>
  )
}

export default SettingsView
