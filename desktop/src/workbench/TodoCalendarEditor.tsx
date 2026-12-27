import { useState } from 'react'
import type { CalendarRecurrence, LocalCalendarEvent } from '../bridge/hubCalendar'
import { formatIsoDate } from './lunarCalendar'

export const CALENDAR_DAY_MS = 86_400_000
const TIME_LIMIT = 253_402_300_799_999

export function utcCalendarDate(ms: number) {
  return new Date(ms).toISOString().slice(0, 10)
}

export function localCalendarTime(ms: number) {
  const date = new Date(ms)
  const clock = [date.getHours(), date.getMinutes(), date.getSeconds()]
    .map(value => String(value).padStart(2, '0')).join(':')
  return `${formatIsoDate(date)}T${clock}`
}

export function newCalendarEvent(date: string, id: string): LocalCalendarEvent {
  return {
    id, title: '', allDay: false, completed: false, recurrence: { frequency: 'none' }, remindBeforeMinutes: [],
    startMs: new Date(`${date}T09:00`).getTime(), endMs: new Date(`${date}T10:00`).getTime(),
  }
}

function parseTime(value: string, allDay: boolean) {
  if (allDay) return Date.parse(`${value}T00:00:00Z`)
  const ms = new Date(value).getTime()
  return Number.isFinite(ms) && localCalendarTime(ms).slice(0, value.length) === value ? ms : NaN
}

export function TodoCalendarEditor({ event, isNew, language, close, save }: {
  event: LocalCalendarEvent
  isNew: boolean
  language: 'zh' | 'en'
  close: () => void
  save: (event: LocalCalendarEvent) => Promise<string | undefined>
}) {
  const zh = language === 'zh'
  const t = (cn: string, en: string) => zh ? cn : en
  const [title, setTitle] = useState(event.title)
  const [allDay, setAllDay] = useState(event.allDay)
  const [start, setStart] = useState(() => event.allDay ? utcCalendarDate(event.startMs) : localCalendarTime(event.startMs))
  const [end, setEnd] = useState(() => event.allDay ? utcCalendarDate(event.endMs - CALENDAR_DAY_MS) : localCalendarTime(event.endMs))
  const [frequency, setFrequency] = useState(event.recurrence.frequency)
  const [interval, setInterval] = useState(event.recurrence.frequency === 'none' ? 1 : event.recurrence.interval)
  const [count, setCount] = useState(event.recurrence.frequency === 'none' ? '' : String(event.recurrence.count ?? ''))
  const [until, setUntil] = useState(event.recurrence.frequency === 'none' ? '' : event.recurrence.until_date ?? '')
  const [reminder, setReminder] = useState(event.remindBeforeMinutes.join(','))
  const [error, setError] = useState<string>()
  const [busy, setBusy] = useState(false)
  const startMs = parseTime(start, allDay)
  const endMs = parseTime(end, allDay) + (allDay ? CALENDAR_DAY_MS : 0)
  const leads = reminder.trim() ? reminder.split(',').map(value => value.trim()) : []
  const validLeads = leads.length <= 8 && leads.every(value => /^\d+$/.test(value) && Number(value) <= 10080)
  const startDate = start.slice(0, 10)
  const utcStart = Number.isFinite(startMs) ? utcCalendarDate(startMs) : ''
  const frequencyValid = frequency === 'none' || (
    Number.isInteger(interval) && interval >= 1 && interval <= 365 &&
    (!count || (/^\d+$/.test(count) && Number(count) >= 1 && Number(count) <= 4096)) &&
    (!until || (!count && until >= utcStart))
  )
  const valid = title.trim().length > 0 && startMs >= 0 && endMs > startMs && endMs <= TIME_LIMIT && validLeads && frequencyValid

  function changeAllDay(next: boolean) {
    setAllDay(next)
    setStart(next ? startDate : `${startDate}T09:00`)
    setEnd(next ? end.slice(0, 10) : `${end.slice(0, 10)}T10:00`)
  }

  async function submit() {
    if (busy || !valid) return
    const recurrence: CalendarRecurrence = frequency === 'none' ? { frequency } : {
      frequency, interval,
      ...(count ? { count: Number(count) } : {}),
      ...(until ? { until_date: until } : {}),
    }
    setBusy(true)
    setError(undefined)
    try {
      setError(await save({
        ...event, title: title.trim(), startMs, endMs, allDay, recurrence,
        remindBeforeMinutes: Array.from(new Set(leads.map(Number))),
      }))
    } finally {
      setBusy(false)
    }
  }

  return <section className="hub-page" data-calendar-editor aria-busy={busy} data-search-dirty="true" aria-label={t('日程编辑', 'Calendar event editor')}
    onKeyDown={event => { if (event.key === 'Escape' && !busy && !event.nativeEvent.isComposing) { event.preventDefault(); close() } }}>
    <h1 className="hub-title">{isNew ? t('新建日程', 'New calendar event') : t('编辑日程', 'Edit calendar event')}</h1>
    <form className="hub-card" style={{ display: 'grid', gap: 12, padding: 16, maxWidth: 700 }}
      onSubmit={event => { event.preventDefault(); void submit() }}>
      <label>{t('日程名称', 'Event title')} <input autoFocus className="hub-input" value={title}
        onChange={event => setTitle(event.target.value)} required maxLength={200} disabled={busy} /></label>
      <label><input type="checkbox" checked={allDay} disabled={busy} onChange={event => changeAllDay(event.target.checked)} />
        {t('全天', 'All day')}</label>
      <label>{t('开始', 'Starts')} <input className="hub-input" type={allDay ? 'date' : 'datetime-local'} value={start}
        step={allDay ? undefined : 1} onChange={event => setStart(event.target.value)} required disabled={busy} /></label>
      <label>{allDay ? t('截止日期', 'Last day') : t('结束', 'Ends')} <input className="hub-input" type={allDay ? 'date' : 'datetime-local'}
        step={allDay ? undefined : 1} value={end} onChange={event => setEnd(event.target.value)} required disabled={busy} /></label>
      <label>{t('重复', 'Repeat')} <select className="hub-select" value={frequency} disabled={busy}
        onChange={event => setFrequency(event.target.value as CalendarRecurrence['frequency'])}>
        <option value="none">{t('不重复', 'Does not repeat')}</option>
        <option value="daily">{t('每天', 'Daily')}</option>
        <option value="weekly">{t('每周', 'Weekly')}</option>
        <option value="monthly">{t('每月', 'Monthly')}</option>
      </select></label>
      {frequency !== 'none' && <>
        <label>{t('重复间隔', 'Repeat interval')} <input className="hub-input" type="number" min={1} max={365} step={1}
          value={interval} disabled={busy} onChange={event => setInterval(Number(event.target.value))} /></label>
        <label>{t('重复次数', 'Number of occurrences')} <input className="hub-input" type="number" min={1} max={4096} step={1}
          value={count} disabled={busy || !!until} onChange={event => setCount(event.target.value)} /></label>
        <label>{t('重复截止日（UTC）', 'Repeat through (UTC)')} <input className="hub-input" type="date"
          value={until} min={utcStart} disabled={busy || !!count} onChange={event => setUntil(event.target.value)} /></label>
        {!allDay && <p className="hub-subtitle">{t('时段按 UTC 重复，所在时区的显示时间可能随夏令时变化。',
          'Timed events repeat in UTC. Displayed times may change with daylight saving time.')}</p>}
      </>}
      <label>{t('提前提醒（分钟，逗号分隔）', 'Reminder lead time (minutes, comma-separated)')}
        <input className="hub-input" value={reminder} disabled={busy}
          onChange={event => setReminder(event.target.value)} placeholder={t('不提醒', 'No reminder')} />
      </label>
      {start && end && !(endMs > startMs) && <p role="alert">{t('请选择有效的起止时间。', 'Enter a valid start and end.')}</p>}
      {!validLeads && <p role="alert">{t('最多填写 8 个 0–10080 分钟的整数。', 'Enter up to eight integers from 0 to 10080.')}</p>}
      {error && <p role="alert">{error}</p>}
      <div style={{ display: 'flex', gap: 8 }}>
        <button type="submit" className="hub-btn hub-btn--primary" disabled={!valid || busy}>{t('保存日程', 'Save event')}</button>
        <button type="button" className="hub-btn" disabled={busy} onClick={close}>{t('取消', 'Cancel')}</button>
      </div>
    </form>
  </section>
}
