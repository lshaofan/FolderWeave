import { useRef, useState } from 'react'
import {
  applyCalendarHolidayPack, applyCalendarImport, previewCalendarImport, type CalendarImport,
} from '../bridge/hubCalendar'
import { errorCode } from '../bridge/errors'
import { utcCalendarDate } from './TodoCalendarEditor'

export function calendarError(error: unknown, language: 'zh' | 'en') {
  const zh = language === 'zh'
  switch (errorCode(error)) {
    case 'STALE_CALENDAR': return zh ? '日历已变化，请重新打开后核对。' : 'The calendar changed. Reopen it and review.'
    case 'INVALID_ICS': return zh ? '无法读取此 ICS 文件，请核对格式。' : 'The ICS file is invalid. Check its format.'
    case 'UNSUPPORTED_ICS': return zh ? '此 ICS 含不支持的时区或重复规则。' : 'This ICS uses an unsupported timezone or recurrence rule.'
    case 'ALREADY_EXISTS':
    case 'TARGET_EXISTS': return zh ? '同名文件已存在，请另选文件名。' : 'A file with this name exists. Choose another name.'
    case 'CALENDAR_LIMIT': return zh ? '日程达到上限。' : 'The calendar reached its event limit.'
    case 'INVALID_HOLIDAY_PACK': return zh ? '调休包格式无效。' : 'The holiday pack is invalid.'
    default: return zh ? '日历操作失败，请重试。' : 'Calendar operation failed. Try again.'
  }
}

function readLocalFile(file: File) {
  return new Promise<string>((resolve, reject) => {
    const reader = new FileReader()
    reader.onerror = reader.onabort = reject
    reader.onload = () => {
      try {
        resolve(new TextDecoder('utf-8', { fatal: true }).decode(reader.result as ArrayBuffer))
      } catch (error) {
        reject(error)
      }
    }
    reader.readAsArrayBuffer(file)
  })
}

export function TodoCalendarExchange({ session, spaceId, language, close, finish, holidayRevision }: {
  session: string
  spaceId: string
  language: 'zh' | 'en'
  close: () => void
  finish: (count: number) => void
  holidayRevision?: number
}) {
  const zh = language === 'zh'
  const [draft, setDraft] = useState<{ text: string; fileName: string; preview?: CalendarImport; holidayCount?: number }>()
  const [error, setError] = useState<string>()
  const [busy, setBusy] = useState(false)
  const pending = useRef(false)
  const holiday = holidayRevision !== undefined

  async function choose(file?: File) {
    if (!file || pending.current) return
    setDraft(undefined)
    setError(undefined)
    if (file.size > (holiday ? 512 * 1024 : 2 * 1024 * 1024)) {
      setError(zh ? '文件超过大小限制。' : 'The file exceeds the size limit.')
      return
    }
    pending.current = true
    setBusy(true)
    try {
      const text = await readLocalFile(file)
      if (holiday) {
        const pack = JSON.parse(text) as { entries?: unknown[] }
        if (!Array.isArray(pack?.entries) || !pack.entries.length) throw { code: 'INVALID_HOLIDAY_PACK' }
        setDraft({ text, fileName: file.name, holidayCount: pack.entries.length })
      } else {
        const preview = await previewCalendarImport(session, spaceId, text)
        setDraft({ text, fileName: file.name, preview })
      }
    } catch (reason) {
      setError(calendarError(reason, language))
    } finally {
      pending.current = false
      setBusy(false)
    }
  }

  async function apply() {
    if (pending.current || !draft || (!draft.holidayCount && !draft.preview?.events.length)) return
    pending.current = true
    setBusy(true)
    setError(undefined)
    try {
      if (holidayRevision !== undefined && draft.holidayCount) {
        await applyCalendarHolidayPack(session, { spaceId, revision: holidayRevision }, draft.text)
        finish(draft.holidayCount)
      } else if (draft.preview) {
        await applyCalendarImport(session, { spaceId, revision: draft.preview.revision }, draft.text)
        finish(draft.preview.events.length)
      }
    } catch (reason) {
      setError(calendarError(reason, language))
    } finally {
      pending.current = false
      setBusy(false)
    }
  }

  return <section className="hub-page" aria-label={zh ? '导入日历' : 'Import calendar'} data-calendar-editor aria-busy={busy} data-search-dirty={!!draft || busy}>
    <h1 className="hub-title">{holiday ? (zh ? '导入调休包' : 'Import holiday pack') : (zh ? '导入 ICS' : 'Import ICS')}</h1>
    <label>{holiday ? (zh ? '选择 JSON 调休包' : 'Select holiday pack JSON') : (zh ? '选择 ICS 文件' : 'Select ICS file')}
      <input type="file" accept={holiday ? '.json,application/json' : '.ics,text/calendar'} disabled={busy}
      onChange={event => { void choose(event.target.files?.[0]); event.target.value = '' }} /></label>
    {busy && <p role="status">{zh ? '处理中…' : 'Working…'}</p>}
    {error && <p role="alert">{error}</p>}
    {draft?.holidayCount && <p>{draft.fileName} · {zh ? `${draft.holidayCount} 个日期` : `${draft.holidayCount} date${draft.holidayCount === 1 ? '' : 's'}`}</p>}
    {draft?.preview && <>
      <p>{draft.fileName} · {zh ? `新增 ${draft.preview.events.length}，跳过重复 ${draft.preview.duplicates}`
        : `${draft.preview.events.length} to add, ${draft.preview.duplicates} duplicate${draft.preview.duplicates === 1 ? '' : 's'} skipped`}</p>
      <ul>{draft.preview.events.map(event => <li key={event.id}>
        {event.title} · {event.allDay ? utcCalendarDate(event.startMs) : new Date(event.startMs).toLocaleString(zh ? 'zh-CN' : 'en-US')}
      </li>)}</ul>
    </>}
    <div style={{ display: 'flex', gap: 8 }}>
      <button type="button" className="hub-btn hub-btn--primary" disabled={busy || (!draft?.holidayCount && !draft?.preview?.events.length)}
        onClick={() => void apply()}>{zh ? '确认导入' : 'Confirm import'}</button>
      <button type="button" className="hub-btn" disabled={busy} onClick={close}>{zh ? '取消' : 'Cancel'}</button>
    </div>
  </section>
}
