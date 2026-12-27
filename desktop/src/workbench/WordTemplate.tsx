import { useLayoutEffect, useMemo, useRef, useState } from 'react'
import { ArrowLeft, FileText, Save } from 'lucide-react'
import type { HubState } from '../bridge/hub'
import { errorCode } from '../bridge/errors'
import {
  exportWord,
  previewWord,
  wordFields,
  type WordField,
  type WordMappings,
  type WordPreview,
} from '../bridge/hubWordTemplate'
import { versionLabels } from './versions/useVisibleVersions'
import { wordError, wordWarnings } from './wordErrors'
import './wordTemplate.css'

type Props = {
  session: string
  state: HubState
  zh: boolean
  busy: boolean
  readOnly: boolean
  blocked: boolean
  back: () => void
  expired: () => void
  stale: () => void
}
const fieldNames: Record<WordField, [string, string]> = {
  name: ['项目名称', 'Project name'],
  code: ['项目编号', 'Project code'],
  department: ['对接部门', 'Coordinating department'],
  location: ['地点', 'Location'],
  startDate: ['开始日期', 'Start date'],
  dueDate: ['截止日期', 'Due date'],
  progress: ['进度', 'Progress'],
  projectType: ['项目类型', 'Project type'],
  notes: ['项目备注', 'Project notes'],
}
function encode(file: File) {
  return new Promise<string>((resolve, reject) => {
    const reader = new FileReader()
    reader.onload = () => {
      const result = String(reader.result)
      const separator = result.indexOf(',')
      if (separator < 0 || separator === result.length - 1) reject({ code: 'READ_FAILED' })
      else resolve(result.slice(separator + 1))
    }
    reader.onabort = reader.onerror = () => reject({ code: 'READ_FAILED' })
    reader.readAsDataURL(file)
  })
}
export function WordTemplate({ session, state, zh, busy, readOnly, blocked, back, expired, stale }: Props) {
  const t = (cn: string, en: string) => (zh ? cn : en)
  const showCode = state.prefs.fieldLabels.code?.visibility !== 'hidden'
  const labels = useMemo(() => {
    // 保留同名项目原有序号。编号拼接后可能与另一项目的完整名称相同。
    const names = versionLabels(state.projects)
    return versionLabels(
      state.projects.map(({ id, code }) => ({
        id,
        name: (names.get(id)! + (showCode && code ? ' · ' + code : '')).trim().replace(/\s+/g, ' '),
      })),
    )
  }, [state.projects, showCode])
  const [projectId, selectProject] = useState(state.projects.length === 1 ? state.projects[0]!.id : '')
  const [file, selectFile] = useState<File>()
  const [choices, setChoices] = useState<WordMappings>({})
  const [includeSensitive, include] = useState(false)
  const [preview, show] = useState<WordPreview>()
  const [confirmed, approve] = useState(false)
  const [phase, pending] = useState<'ready' | 'preview' | 'save'>('ready')
  const [failure, fail] = useState('')
  const [saved, success] = useState('')
  const serial = useRef(0)
  const title = useRef<HTMLHeadingElement>(null)
  const result = useRef<HTMLHeadingElement>(null)
  const status = useRef<HTMLParagraphElement>(null)
  const project = state.projects.find((p) => p.id === projectId)
  const saving = phase === 'save'
  const locked = blocked || saving || busy
  const dataReady = !!file && !!project && phase === 'ready' && !locked
  const hasFields = preview?.fields.some((row) => row.status === 'filled')
  const canSave = dataReady && confirmed && hasFields && !readOnly
  const scope = { spaceId: state.spaceId, expectedRevision: state.revision }
  useLayoutEffect(() => {
    title.current?.focus()
    return () => {
      serial.current++
    }
  }, [])
  useLayoutEffect(() => {
    if (failure || saved) status.current?.focus()
    else if (confirmed) result.current?.focus()
  }, [confirmed, preview, failure, saved])
  // 核对依据是本次选中的项目、模板和映射。任一改变即撤下所有旧值和另存票据。
  function invalidate(clear: boolean) {
    serial.current++
    pending('ready')
    approve(false)
    fail('')
    success('')
    if (clear) {
      show(undefined)
      setChoices({})
      include(false)
    } else
      show(
        (old) =>
          old && {
            ...old,
            previewId: '',
            suggestedName: '',
            warnings: [],
            fields: old.fields.map((row) => ({ ...row, value: null })),
          },
      )
  }
  function choose(next: File) {
    if (locked) return
    invalidate(true)
    const code =
      !next.size || !/^.+\.docx$/i.test(next.name)
        ? 'BAD_FILE'
        : next.size > 8 * 1024 * 1024
          ? 'FILE_TOO_LARGE'
          : ''
    fail(code)
    selectFile(code ? undefined : next)
  }
  function reject(error: unknown, exporting = false) {
    const code = String(errorCode(error) ?? 'UNKNOWN')
    fail(exporting && code === 'INVALID_INPUT' ? 'BAD_DESTINATION' : code)
    if (code === 'STALE_SESSION') expired()
    if (code === 'STALE_REVISION' || code === 'NOT_FOUND') stale()
    if (code !== 'CANCELLED' && code !== 'TARGET_EXISTS') {
      approve(false)
      show(undefined)
      include(false)
    }
  }
  async function review() {
    if (!file || !dataReady) return
    const token = ++serial.current
    pending('preview')
    fail('')
    success('')
    approve(false)
    show(undefined)
    try {
      const templateBase64 = await encode(file)
      if (token !== serial.current) return
      const next = await previewWord(session, {
        ...scope,
        projectId,
        templateBase64,
        mappings: choices,
        includeSensitive,
      })
      if (token !== serial.current) return
      show(next)
      approve(true)
    } catch (error) {
      if (token === serial.current) reject(error)
    } finally {
      if (token === serial.current) pending('ready')
    }
  }
  async function save() {
    if (!preview?.previewId || !canSave) return
    const token = ++serial.current
    pending('save')
    fail('')
    try {
      const name = await exportWord(session, preview.previewId, { ...scope, operationId: crypto.randomUUID() })
      if (token !== serial.current) return
      success(name)
      show(undefined)
      approve(false)
      include(false)
      setChoices({})
    } catch (error) {
      if (token === serial.current) reject(error, true)
    } finally {
      if (token === serial.current) pending('ready')
    }
  }
  const notice = (
    <p
      className="word-message"
      tabIndex={-1}
      ref={status}
      role={failure && failure !== 'CANCELLED' ? 'alert' : 'status'}
    >
      {saved ? t('已另存为 ', 'Saved as ') + saved : wordError(failure, zh)}
    </p>
  )
  return (
    <section className="hub-page word-template" aria-label={t('Word 模板', 'Word template')}>
      <header className="hub-topbar">
        <div className="hub-topbar-title-row">
          <button type="button" className="hub-btn" disabled={saving} onClick={back}>
            <ArrowLeft size={14} />
            {t('返回项目', 'Back to projects')}
          </button>
          <h1 className="hub-title" ref={title} tabIndex={-1}>
            {t('Word 模板', 'Word template')}
          </h1>
        </div>
      </header>
      <div className="word-controls">
        <label>
          {t('选择项目', 'Select project')}
          <select
            className="hub-select"
            disabled={locked}
            value={projectId}
            onChange={(e) => {
              invalidate(true)
              selectProject(e.target.value)
            }}
          >
            <option value="">{t('请选择项目', 'Choose a project')}</option>
            {state.projects.map((p) => (
              <option value={p.id} key={p.id}>
                {labels.get(p.id)}
              </option>
            ))}
          </select>
        </label>
        <div className="word-choose">
          <label className="hub-btn">
            <FileText size={15} />
            {t('选择 DOCX 模板', 'Choose DOCX template')}
            <input
              type="file"
              accept=".docx"
              disabled={locked}
              onChange={(e) => {
                const next = e.target.files?.[0]
                e.target.value = ''
                if (next) choose(next)
              }}
            />
          </label>
          <span title={file?.name}>{file?.name ?? t('本地文件，最多 8 MiB', 'Local file up to 8 MiB')}</span>
        </div>
      </div>
      <div className="word-actions">
        <button className="hub-btn hub-btn--primary" disabled={!dataReady} onClick={review}>
          {phase === 'preview' ? t('正在预览…', 'Preparing…') : t('预览填充', 'Preview fields')}
        </button>
        <label>
          <input
            type="checkbox"
            checked={includeSensitive}
            disabled={locked}
            onChange={(e) => {
              invalidate(false)
              include(e.target.checked)
            }}
          />
          {t('允许填入敏感字段', 'Include sensitive fields')}
        </label>
        {readOnly && <span>{wordError('READ_ONLY', zh)}</span>}
      </div>
      {!preview && (failure || saved) && notice}
      {!preview && !saved && (
        <div className="word-help">
          <h2>{t('在 DOCX 中使用占位符', 'Placeholders in DOCX')}</h2>
          <p>
            {t(
              '在正文、表格、页眉或页脚中写入 {{项目名称}}、{{项目编号}} 等占位符，可重复使用。',
              'Use {{project.name}} and {{project.code}} in the body, tables, headers or footers. Repeated fields are supported.',
            )}
          </p>
          <p>
            {t(
              '委托单位需手动映射。原模板保持不变，未填入的占位符保留原文。',
              'Map the client manually. The original template and unfilled placeholders stay unchanged.',
            )}
          </p>
        </div>
      )}
      {preview && (
        <div className="word-review" aria-busy={saving}>
          <h2 ref={result} tabIndex={-1}>
            {t('核对填充内容', 'Review fields')} · {preview.fields.length}
          </h2>
          {!confirmed && <p role="status">{t('设置已更改，请重新预览。', 'Settings changed. Preview again.')}</p>}
          {confirmed && <p>{t('未填入的占位符保留原文。', 'Unfilled placeholders stay unchanged.')}</p>}
          <ul>
            {preview.fields.map((row) => {
              const mapping = Object.hasOwn(choices, row.key) ? choices[row.key] : (row.field ?? '')
              const token = '{{' + row.key + '}}'
              const status = {
                missing: t('未填写', 'Missing'),
                sensitive: t('已排除敏感值', 'Sensitive value excluded'),
                unknown:
                  mapping === '' && choices[row.key] === ''
                    ? t('保留原文', 'Unchanged')
                    : t('未匹配', 'Unmatched'),
                filled: t('已填入', 'Filled'),
              }
              return (
                <li key={row.key}>
                  <div>
                    <strong>{token}</strong>
                    <small>
                      {t(row.count + ' 处', row.count === 1 ? '1 occurrence' : row.count + ' occurrences')}
                    </small>
                  </div>
                  <select
                    className="hub-select"
                    value={mapping}
                    disabled={locked}
                    aria-label={t('映射 ', 'Map ') + token}
                    onChange={(e) => {
                      invalidate(false)
                      setChoices({ ...choices, [row.key]: e.target.value as WordField | '' })
                    }}
                  >
                    <option value="">{t('保留原文', 'Keep placeholder')}</option>
                    {wordFields.map((key) => (
                      <option key={key} value={key}>
                        {fieldNames[key][zh ? 0 : 1]}
                      </option>
                    ))}
                  </select>
                  <div className="word-value">
                    {confirmed ? (
                      <>
                        <div className="word-labels">
                          <small>{status[row.status]}</small>
                          {row.sensitive && row.status === 'filled' && (
                            <strong>{t('敏感字段', 'Sensitive field')}</strong>
                          )}
                        </div>
                        {row.status === 'filled' && <span>{row.value}</span>}
                      </>
                    ) : (
                      <small>{t('待预览', 'Preview required')}</small>
                    )}
                  </div>
                </li>
              )
            })}
          </ul>
          {confirmed && !hasFields && (
            <p role="status">
              {preview.fields.length
                ? t(
                    '没有可填入的值，请调整映射或检查项目。',
                    'No values to fill. Review mappings or project data.',
                  )
                : t('未找到占位符，请选择其他模板。', 'No placeholders found. Choose another template.')}
            </p>
          )}
          {confirmed && wordWarnings(preview.warnings, zh).map((message) => <p key={message}>{message}</p>)}
          {failure && notice}
          <div className="word-actions">
            <button type="button" className="hub-btn hub-btn--primary" disabled={!canSave} onClick={save}>
              <Save size={15} />
              {saving ? t('正在另存…', 'Saving…') : t('另存为 Word 文档', 'Save Word document as')}
            </button>
            {confirmed && <span>{preview.suggestedName}</span>}
            {!confirmed && (
              <button className="hub-btn" disabled={!dataReady} onClick={review}>
                {t('重新预览', 'Preview again')}
              </button>
            )}
          </div>
        </div>
      )}
    </section>
  )
}
