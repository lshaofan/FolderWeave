import { useEffect, useId, useLayoutEffect, useRef, useState } from 'react'
import { ArrowLeft, HardDrive } from 'lucide-react'
import { applyMigration, previewMigration, type MigrationPreview } from './bridge/migration'
import { errorCode } from './bridge/errors'
import './styles/migration.css'

type Props = {
  session: string
  cursor: string
  language: 'zh' | 'en'
  busy: boolean
  onBusy: (busy: boolean) => void
  onChanged: () => void | Promise<string | void>
  onStep?: (open: boolean) => void
  active?: boolean
  onExpired: () => void
}

const ignore = '/.folderweave/\n/.folderweave-init-*/\n/.folderweave-recovery-*/'
const copy = {
  zh: {
    back: '返回目录', moveTitle: '迁移确认', recoverTitle: '恢复确认', topic: '主题', source: '当前位置', target: '目标位置',
    refreshing: '正在重新读取目录…', refreshFailed: '，目录刷新失败，请重新读取', retry: '重新读取目录',
    open: '存储与恢复', cancel: '取消', project: '项目内 .folderweave', private: '本机私有存储',
    checking: '正在检查项目与可用空间…', applying: '正在切换存储…', confirm: '确认迁移',
    restore: '恢复建档', rollback: '回滚中断的迁移', done: '迁移完成', recovered: '恢复完成',
    keep: '原位置保留临时恢复副本，原件不变。', need: '预计需要', free: '可用',
    copy: '复制 Git 忽略规则', copied: '已复制', manual: '请选中规则手动复制',
    NO_RECOVERY: '没有可恢复的建档记录', INSUFFICIENT_SPACE: '目标空间不足，请腾出空间后再试',
    READ_ONLY: '当前为只读，无法更改存储', INVALID_PROJECT: '项目不完整或含有未知文件，请检查存储',
    NEWER_FORMAT: '项目格式较新，请更新织档后再试', STORAGE_CHANGED: '项目已变化或两处存储有冲突，请重新检查',
    failed: '无法切换存储，请重新检查目录和访问权限',
  },
  en: {
    back: 'Back to directory', moveTitle: 'Review migration', recoverTitle: 'Review recovery', topic: 'Topic', source: 'Current location', target: 'Destination',
    refreshing: 'Reloading directory…', refreshFailed: '. Directory refresh failed. Reload the directory.', retry: 'Reload directory',
    open: 'Storage & recovery', cancel: 'Cancel', project: '.folderweave in this folder', private: 'Private on this device',
    checking: 'Checking project and free space…', applying: 'Updating storage…', confirm: 'Confirm migration',
    restore: 'Recover project', rollback: 'Roll back interrupted migration', done: 'Migration complete', recovered: 'Recovery complete',
    keep: 'A temporary recovery copy stays at the source. Original files stay in place.', need: 'Estimated space', free: 'Available',
    copy: 'Copy Git ignore rules', copied: 'Copied', manual: 'Select the rules and copy manually.',
    NO_RECOVERY: 'No interrupted project creation found.', INSUFFICIENT_SPACE: 'Free up space at the destination and try again.',
    READ_ONLY: 'Storage cannot be changed in read-only mode.', INVALID_PROJECT: 'Incomplete project or unknown files. Check storage.',
    NEWER_FORMAT: 'Update FolderWeave to open this newer format.', STORAGE_CHANGED: 'The project changed or both locations conflict. Check again.',
    failed: 'Could not change storage. Check the folder and permissions.',
  },
}

function bytes(value: number) {
  const unit = Math.min(4, Math.max(0, Math.floor(Math.log2(value || 1) / 10)))
  return `${Number((value / 1024 ** unit).toFixed(1))} ${['B', 'KiB', 'MiB', 'GiB', 'TiB'][unit]}`
}

function message(code: unknown) {
  switch (code) {
    case 'NO_RECOVERY': case 'INSUFFICIENT_SPACE': case 'READ_ONLY':
    case 'INVALID_PROJECT': case 'NEWER_FORMAT': case 'STORAGE_CHANGED': return code
    default: return 'failed'
  }
}

type Result = { cursor: string; label: 'done' | 'recovered'; retry: boolean }

export function Migration({ session, cursor, language, busy, onBusy, onChanged, onExpired, onStep, active = true }: Props) {
  const t = copy[language]
  const id = useId()
  const trigger = useRef<HTMLButtonElement>(null)
  const title = useRef<HTMLHeadingElement>(null)
  const returning = useRef(false)
  const pending = useRef(false)
  const live = useRef(false)
  const [preview, setPreview] = useState<{ cursor: string; plan: MigrationPreview }>()
  const [status, setStatus] = useState<'checking' | 'applying' | 'refreshing'>()
  const [failure, setFailure] = useState<{ cursor: string; message: ReturnType<typeof message> }>()
  const [outcome, setOutcome] = useState<Result>()
  const [clipboard, setClipboard] = useState<'manual' | 'copied'>()
  const plan = preview?.cursor === cursor ? preview.plan : undefined
  const result = outcome?.cursor === cursor ? outcome : undefined
  const insufficient = !!plan && plan.availableBytes < plan.requiredBytes
  const blocked = busy || !!status
  useEffect(() => { live.current = true; return () => { live.current = false } }, [])
  useLayoutEffect(() => {
    if (!active) return
    if (plan) title.current?.focus()
    else if (returning.current && !status) {
      returning.current = false
      trigger.current?.focus()
    }
  }, [active, plan, status])

  function leaveStep() {
    returning.current = true
    setPreview(undefined)
    setClipboard(undefined)
    onStep?.(false)
  }

  async function run(confirm?: MigrationPreview) {
    if (pending.current || blocked || (confirm && insufficient)) return
    pending.current = true
    onBusy(true)
    setFailure(undefined)
    setClipboard(undefined)
    let applied = result?.retry ? result.label : undefined
    try {
      if (confirm) {
        setStatus('applying')
        await applyMigration(session, cursor, confirm)
        applied = confirm.recovery ? 'recovered' : 'done'
      }
      if (applied) {
        setStatus('refreshing')
        const next = await onChanged()
        if (live.current) {
          setOutcome({ cursor: next ?? cursor, label: applied, retry: false })
          leaveStep()
        }
      } else {
        setOutcome(undefined)
        setStatus('checking')
        const next = await previewMigration(session, cursor)
        if (live.current) {
          setPreview({ cursor, plan: next })
          onStep?.(true)
        }
      }
    } catch (error) {
      if (!live.current) return
      leaveStep()
      const code = errorCode(error)
      if (code === 'STALE_SESSION') onExpired()
      else if (applied) setOutcome({ cursor, label: applied, retry: true })
      else setFailure({ cursor, message: message(code) })
    } finally {
      pending.current = false
      if (live.current) setStatus(undefined)
      onBusy(false)
    }
  }

  async function copyIgnore() {
    try {
      await navigator.clipboard.writeText(ignore)
      setClipboard('copied')
    } catch { setClipboard('manual') }
  }

  if (!plan) return <div className="migration">
    <button type="button" ref={trigger} aria-disabled={blocked} onClick={() => void run()}>
      <HardDrive aria-hidden="true" />{result?.retry ? t.retry : t.open}
    </button>
    {status && <span role="status">{t[status]}</span>}
    {!status && result && (result.retry
      ? <span role="alert">{t[result.label]}{t.refreshFailed}</span>
      : <span role="status" className="migration-complete">{t[result.label]}</span>)}
    {failure?.cursor === cursor && <span role={failure.message === 'NO_RECOVERY' ? 'status' : 'alert'}>{t[failure.message]}</span>}
  </div>

  return <section className="migration-plan" aria-labelledby={id} onKeyDown={event => {
    if (event.key === 'Escape' && !event.nativeEvent.isComposing) {
      event.stopPropagation()
      if (!blocked) leaveStep()
    }
  }}>
    <button type="button" className="migration-back" disabled={blocked} onClick={leaveStep}><ArrowLeft aria-hidden="true" />{t.back}</button>
    <h2 id={id} tabIndex={-1} ref={title}>{plan.recovery ? t.recoverTitle : t.moveTitle}</h2>
    <dl>
      <dt>{t.topic}</dt><dd><strong dir="auto">{plan.topic}</strong> · v{plan.formatVersion}</dd>
      {plan.source !== plan.target && <><dt>{t.source}</dt><dd>{t[plan.source]}</dd></>}
      <dt>{t.target}</dt><dd>{t[plan.target]}</dd>
      <dt>{t.need}</dt><dd>{bytes(plan.requiredBytes)} · {t.free} {bytes(plan.availableBytes)}</dd>
    </dl>
    <p>{t.keep}</p>
    {insufficient && <p role="alert">{t.INSUFFICIENT_SPACE}</p>}
    {status && <p role="status">{t[status]}</p>}
    <div className="migration-actions">
      <button type="button" className="primary" disabled={blocked || insufficient} onClick={() => void run(plan)}>
        {!plan.recovery ? t.confirm : plan.source === plan.target ? t.restore : t.rollback}
      </button>
      <button type="button" disabled={blocked} onClick={leaveStep}>{t.cancel}</button>
      {plan.git && <button type="button" disabled={blocked} onClick={copyIgnore}>{t.copy}</button>}
      {clipboard && <span role="status">{t[clipboard]}</span>}
    </div>
    {clipboard === 'manual' && <code>{ignore}</code>}
  </section>
}
