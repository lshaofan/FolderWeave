import { useEffect, useState, useSyncExternalStore } from 'react'
import {
  AlertTriangle,
  CheckCircle2,
  Download,
  RefreshCw,
  RotateCw,
  ShieldCheck,
} from 'lucide-react'
import {
  CNB_RELEASES_URL,
  GITHUB_RELEASES_URL,
  loadSavedAutoCheckInterval,
  loadSavedUpdateSourceMode,
  saveAutoCheckInterval,
  saveUpdateSourceMode,
  subscribeUpdateSettings,
  updatePreferenceError,
  updaterCheck,
  updaterInstall,
  updaterRelaunch,
  type UpdateAutoCheckInterval,
  type UpdateCheckResult,
  type UpdateInstallResult,
  type UpdateProgressDetail,
  type UpdateSourceMode,
} from '../bridge/updater'

export type UpdaterPanelProps = {
  language: 'zh' | 'en'
  currentVersion: string
  detectedUpdate?: UpdateCheckResult | null
  onUpdateResult?: (result: UpdateCheckResult | null) => void
  checkUpdate?: typeof updaterCheck
  installUpdate?: typeof updaterInstall
  relaunchApp?: typeof updaterRelaunch
}

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`
}

function sourceLabel(source: 'cnb' | 'github' | null, zh: boolean): string {
  if (source === 'cnb') return zh ? 'CNB 国内高速源' : 'CNB China Mirror'
  if (source === 'github') return zh ? 'GitHub 国际源' : 'GitHub Releases'
  return ''
}

export function UpdaterPanel({
  language,
  currentVersion,
  detectedUpdate = null,
  onUpdateResult,
  checkUpdate = updaterCheck,
  installUpdate = updaterInstall,
  relaunchApp = updaterRelaunch,
}: UpdaterPanelProps) {
  const zh = language === 'zh'
  const mode = useSyncExternalStore(subscribeUpdateSettings, loadSavedUpdateSourceMode)
  const autoCheck = useSyncExternalStore(subscribeUpdateSettings, loadSavedAutoCheckInterval)
  const preferenceError = useSyncExternalStore(subscribeUpdateSettings, updatePreferenceError)
  const [savingMode, setSavingMode] = useState(false)
  const [phase, setPhase] = useState<'idle' | 'checking' | 'installing' | 'installed'>('idle')
  const [result, setResult] = useState<UpdateCheckResult | null>(detectedUpdate)
  const [installed, setInstalled] = useState<UpdateInstallResult | null>(null)
  const [progress, setProgress] = useState<UpdateProgressDetail | null>(null)
  const [error, setError] = useState<string | null>(null)

  useEffect(() => {
    if (mode === 'offline') {
      setResult(null)
      setError(null)
    } else if (detectedUpdate && detectedUpdate.status === 'update_available') {
      setResult((prev) => prev ?? detectedUpdate)
    }
  }, [detectedUpdate, mode])

  useEffect(() => {
    const onProgress = (event: Event) => {
      const detail = (event as CustomEvent<UpdateProgressDetail>).detail
      if (detail) setProgress(detail)
    }
    window.addEventListener('folderweave-update-progress', onProgress)
    return () => window.removeEventListener('folderweave-update-progress', onProgress)
  }, [])

  const handleModeChange = async (next: UpdateSourceMode) => {
    setSavingMode(true)
    setError(null)
    setResult(null)
    onUpdateResult?.(null)
    await saveUpdateSourceMode(next)
    setSavingMode(false)
  }

  const handleAutoCheckChange = (next: UpdateAutoCheckInterval) => {
    saveAutoCheckInterval(next)
  }

  const handleCheck = async () => {
    setError(null)
    setInstalled(null)
    setProgress(null)
    if (mode === 'offline' || loadSavedUpdateSourceMode() === 'offline') {
      const blocked: UpdateCheckResult = {
        status: 'offline_blocked',
        currentVersion,
        latestVersion: null,
        notes: null,
        pubDate: null,
        resolvedSource: null,
        fallbackUsed: false,
        attemptedSources: [],
      }
      setResult(blocked)
      onUpdateResult?.(null)
      return
    }
    setPhase('checking')
    try {
      const checked = await checkUpdate(mode)
      if (loadSavedUpdateSourceMode() !== mode) return
      setResult(checked)
      onUpdateResult?.(checked.status === 'update_available' ? checked : null)
    } catch (err) {
      setResult(null)
      setError(typeof err === 'string' ? err : err instanceof Error ? err.message : String(err))
    } finally {
      setPhase('idle')
    }
  }

  const handleInstall = async () => {
    if (mode === 'offline' || loadSavedUpdateSourceMode() === 'offline') return
    setError(null)
    setProgress({ stage: 'downloading', downloaded: 0, total: null })
    setPhase('installing')
    try {
      const reply = await installUpdate(mode)
      setInstalled(reply)
      setPhase('installed')
    } catch (err) {
      setError(typeof err === 'string' ? err : err instanceof Error ? err.message : String(err))
      setPhase('idle')
    }
  }

  const handleRelaunch = async () => {
    try {
      await relaunchApp()
    } catch (err) {
      setError(typeof err === 'string' ? err : err instanceof Error ? err.message : String(err))
    }
  }

  const percent =
    progress?.stage === 'downloading' && progress.total && progress.total > 0
      ? Math.min(100, Math.round(((progress.downloaded ?? 0) / progress.total) * 100))
      : null

  return (
    <section
      className="hub-card"
      aria-label={zh ? '软件更新' : 'Software Updates'}
      style={{ padding: 16, display: 'flex', flexDirection: 'column', gap: 12 }}
    >
      <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 8, flexWrap: 'wrap' }}>
        <div style={{ display: 'inline-flex', alignItems: 'center', gap: 8 }}>
          <strong style={{ fontSize: 15 }}>{zh ? '软件更新' : 'Software Updates'}</strong>
          <span
            className="hub-badge"
            style={{ display: 'inline-flex', alignItems: 'center', gap: 4, fontSize: 11 }}
          >
            <ShieldCheck size={12} aria-hidden="true" />
            {zh ? 'Ed25519 签名校验' : 'Ed25519 Verified'}
          </span>
        </div>
        <span style={{ fontSize: 12, color: 'var(--muted)' }}>
          {zh ? `当前版本 v${currentVersion}` : `Current v${currentVersion}`}
        </span>
      </div>

      <div className="hub-detail-form" style={{ alignItems: 'end' }}>
        <label className="hub-modal-field">
          <span>{zh ? '更新源' : 'Source'}</span>
          <select
            aria-label={zh ? '更新源' : 'Update source'}
            className="hub-select"
            value={mode}
            disabled={savingMode || phase === 'checking' || phase === 'installing'}
            onChange={e => handleModeChange(e.target.value as UpdateSourceMode)}
          >
            <option value="auto">
              {zh ? '自动（CNB 国内优先，失败切 GitHub）' : 'Auto (CNB first, GitHub fallback)'}
            </option>
            <option value="cnb">{zh ? '仅 CNB 国内高速源' : 'CNB China Mirror only'}</option>
            <option value="github">{zh ? '仅 GitHub 国际源' : 'GitHub Releases only'}</option>
            <option value="offline">{zh ? '纯离线（禁止联网检查）' : 'Offline (disable checks)'}</option>
          </select>
        </label>

        <label className="hub-modal-field">
          <span>{zh ? '自动检查频率' : 'Auto-check'}</span>
          <select
            aria-label={zh ? '自动检查频率' : 'Auto-check interval'}
            className="hub-select"
            value={autoCheck}
            disabled={mode === 'offline' || phase === 'installing'}
            onChange={e => handleAutoCheckChange(e.target.value as UpdateAutoCheckInterval)}
          >
            <option value="3h">{zh ? '每 3 小时自动检查（推荐）' : 'Every 3 hours (Recommended)'}</option>
            <option value="1h">{zh ? '每 1 小时自动检查' : 'Every 1 hour'}</option>
            <option value="startup">{zh ? '仅启动时自动检查' : 'On startup only'}</option>
            <option value="off">{zh ? '仅手动检查' : 'Manual only'}</option>
          </select>
        </label>
      </div>

      <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 10, flexWrap: 'wrap' }}>
        <div style={{ fontSize: 12, color: 'var(--muted)' }}>
          {mode === 'offline'
            ? zh
              ? '当前为纯离线模式，软件不会发起任何更新请求。'
              : 'Offline mode is active; no update requests will be sent.'
            : autoCheck !== 'off'
              ? zh
                ? '自动检查仅探测新版本并提醒，绝不后台静默下载或安装。'
                : 'Auto-check only notifies you of new releases and never installs silently.'
              : zh
                ? '已设为仅手动检查，点击右侧按钮随时查询新版本。'
                : 'Manual check mode enabled.'}
        </div>
        <button
          type="button"
          className="hub-btn hub-btn--primary"
          disabled={mode === 'offline' || phase === 'checking' || phase === 'installing'}
          onClick={() => void handleCheck()}
        >
          <RefreshCw size={14} aria-hidden="true" />
          {phase === 'checking'
            ? zh ? '正在检查…' : 'Checking…'
            : zh ? '检查更新' : 'Check for Updates'}
        </button>
      </div>

      {result?.status === 'up_to_date' && (
        <div
          role="status"
          style={{
            padding: '10px 12px',
            borderRadius: 8,
            background: 'var(--shell)',
            display: 'flex',
            alignItems: 'center',
            gap: 8,
            fontSize: 13,
          }}
        >
          <CheckCircle2 size={15} style={{ color: 'var(--success)', flexShrink: 0 }} />
          <span>
            {zh
              ? `已是最新版本 v${result.currentVersion}（${sourceLabel(result.resolvedSource, true)}${result.fallbackUsed ? ' · 已自动回退' : ''}）`
              : `Up to date: v${result.currentVersion} (${sourceLabel(result.resolvedSource, false)}${result.fallbackUsed ? ' · fallback' : ''})`}
          </span>
        </div>
      )}

      {mode !== 'offline' && result?.status === 'update_available' && !installed && (
        <div
          role="status"
          style={{
            padding: 12,
            borderRadius: 8,
            background: 'var(--shell)',
            display: 'flex',
            flexDirection: 'column',
            gap: 10,
          }}
        >
          <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 8, flexWrap: 'wrap' }}>
            <div style={{ display: 'inline-flex', alignItems: 'center', gap: 8 }}>
              <strong style={{ fontSize: 14 }}>
                {zh ? `发现新版本 v${result.latestVersion}` : `Update available: v${result.latestVersion}`}
              </strong>
              <span className="hub-badge" style={{ fontSize: 11 }}>
                {sourceLabel(result.resolvedSource, zh)}
                {result.fallbackUsed ? (zh ? ' · 自动回退' : ' · Fallback') : ''}
              </span>
            </div>

            <button
              type="button"
              className="hub-btn hub-btn-primary"
              disabled={phase === 'installing'}
              onClick={() => void handleInstall()}
              style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}
            >
              <Download size={14} aria-hidden="true" />
              {phase === 'installing'
                ? zh ? '正在下载并校验…' : 'Downloading & verifying…'
                : zh ? '下载并安装' : 'Download & Install'}
            </button>
          </div>

          {result.notes && (
            <pre
              style={{
                margin: 0,
                padding: 10,
                borderRadius: 6,
                background: 'var(--surface)',
                fontSize: 12,
                lineHeight: 1.5,
                whiteSpace: 'pre-wrap',
                maxHeight: 160,
                overflowY: 'auto',
                fontFamily: 'inherit',
              }}
            >
              {result.notes}
            </pre>
          )}

          {phase === 'installing' && progress && (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
              <div style={{ fontSize: 12, color: 'var(--muted)' }}>
                {progress.stage === 'installing'
                  ? zh ? '签名校验通过，正在安装更新…' : 'Signature verified, installing update…'
                  : percent !== null
                    ? `${zh ? '下载进度' : 'Downloading'} ${percent}% (${formatBytes(progress.downloaded ?? 0)} / ${formatBytes(progress.total ?? 0)})`
                    : `${zh ? '已下载' : 'Downloaded'} ${formatBytes(progress.downloaded ?? 0)}`}
              </div>
              <div
                style={{
                  height: 6,
                  borderRadius: 999,
                  background: 'var(--border)',
                  overflow: 'hidden',
                }}
              >
                <div
                  style={{
                    height: '100%',
                    width: `${progress.stage === 'installing' ? 100 : percent ?? 30}%`,
                    background: 'var(--accent)',
                    transition: 'width 150ms ease',
                  }}
                />
              </div>
            </div>
          )}
        </div>
      )}

      {installed && (
        <div
          role="status"
          style={{
            padding: 12,
            borderRadius: 8,
            background: 'var(--shell)',
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'space-between',
            gap: 10,
            flexWrap: 'wrap',
          }}
        >
          <div style={{ display: 'inline-flex', alignItems: 'center', gap: 8, fontSize: 13 }}>
            <CheckCircle2 size={16} style={{ color: 'var(--success)', flexShrink: 0 }} />
            <span>
              {zh
                ? `v${installed.installedVersion} 已通过签名校验并安装完成，重启后生效。`
                : `v${installed.installedVersion} verified and installed. Restart to apply.`}
            </span>
          </div>
          <button
            type="button"
            className="hub-btn hub-btn-primary"
            onClick={() => void handleRelaunch()}
            style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}
          >
            <RotateCw size={14} aria-hidden="true" />
            {zh ? '立即重启应用' : 'Restart Now'}
          </button>
        </div>
      )}

      {preferenceError && (
        <div role="alert" className="hub-alert hub-alert--danger">
          {preferenceError === 'read'
            ? (zh ? '无法读取更新偏好，已停用联网更新。' : 'Could not read update preferences. Online updates are disabled.')
            : preferenceError === 'mode'
              ? (zh ? '更新源未能保存，当前窗口已停用联网更新。' : 'Could not save the source. Online updates are disabled in this window.')
              : (zh ? '检查频率未能保存，当前窗口已停用自动检查。' : 'Could not save the interval. Automatic checks are disabled in this window.')}
        </div>
      )}

      {error && (
        <div
          role="alert"
          style={{
            padding: '10px 12px',
            borderRadius: 8,
            background: 'var(--shell)',
            border: '1px solid var(--danger, #c94a4a)',
            display: 'flex',
            flexDirection: 'column',
            gap: 6,
            fontSize: 12,
          }}
        >
          <div style={{ display: 'inline-flex', alignItems: 'center', gap: 6, color: 'var(--danger, #c94a4a)', fontWeight: 600 }}>
            <AlertTriangle size={14} aria-hidden="true" />
            <span>{error}</span>
          </div>
          <div style={{ color: 'var(--muted)' }}>
            {zh
              ? `也可前往 CNB 国内镜像（${CNB_RELEASES_URL}）或 GitHub（${GITHUB_RELEASES_URL}）手动下载安装包。`
              : `You can also download installers manually from CNB (${CNB_RELEASES_URL}) or GitHub (${GITHUB_RELEASES_URL}).`}
          </div>
        </div>
      )}
    </section>
  )
}
