import { useRef, type ReactNode } from 'react'
import type { CalendarOccurrence, LocalCalendarEvent } from '../bridge/hubCalendar'
import { formatIsoDate } from './lunarCalendar'

export type ScheduledItem = { event: LocalCalendarEvent; occurrence: CalendarOccurrence }

const HOURS = Array.from({ length: 24 }, (_, index) => index)

export function TodoCalendarDay({ date, language, allDay, timed, open, proposeMove }: {
  date: string
  language: 'zh' | 'en'
  allDay: ReactNode[]
  timed: ScheduledItem[]
  open: (event: LocalCalendarEvent) => void
  proposeMove?: (event: LocalCalendarEvent) => void
}) {
  const zh = language === 'zh'
  const dragged = useRef<ScheduledItem>(undefined)
  return <section aria-label={zh ? '日视图' : 'Day view'} style={{ padding: 12, overflowY: 'auto' }}>
    <h3>{zh ? '全天' : 'All day'}</h3>
    {allDay.length ? allDay : <p>{zh ? '没有全天事项' : 'No all-day items'}</p>}
    <h3>{zh ? '时段' : 'Timed events'}</h3>
    <div style={{ display: 'grid', marginTop: 8 }}>
      {HOURS.map(hour => {
        const label = `${String(hour).padStart(2, '0')}:00`
        return <div key={hour} aria-label={label} style={{
          display: 'grid', gridTemplateColumns: '54px minmax(0, 1fr)', alignItems: 'start',
          minHeight: 34, borderTop: '1px solid var(--line)', padding: '4px 0',
        }} onDragOver={event => {
          if (!dragged.current || !proposeMove) return
          event.preventDefault()
          event.dataTransfer.dropEffect = 'move'
        }} onDrop={event => {
          const source = dragged.current
          if (!source || !proposeMove) return
          event.preventDefault()
          dragged.current = undefined
          const start = new Date(source.event.startMs)
          start.setHours(hour)
          const duration = source.event.endMs - source.event.startMs
          if (start.getHours() === hour && start.getTime() !== source.event.startMs) {
            proposeMove({ ...source.event, startMs: start.getTime(), endMs: start.getTime() + duration })
          }
        }}>
          <span className="hub-subtitle">{label}</span>
          <div>{timed.filter(({ occurrence }) => {
            const start = new Date(occurrence.occurrenceStartMs)
            return (formatIsoDate(start) < date ? 0 : start.getHours()) === hour
          }).map(item => {
            const { event, occurrence } = item
            const firstDay = formatIsoDate(new Date(occurrence.occurrenceStartMs)) === date
            const canDrag = !!proposeMove && firstDay && event.recurrence.frequency === 'none'
            const clock = (ms: number) => new Date(ms).toLocaleTimeString(language === 'zh' ? 'zh-CN' : 'en-US', {
              hour: '2-digit', minute: '2-digit', hourCycle: 'h23',
            })
            return <button type="button" className="hub-btn" key={occurrence.occurrenceKey}
              style={{ textDecoration: event.completed ? 'line-through' : undefined }}
              draggable={canDrag} onClick={() => open(event)}
              onDragStart={canDrag ? e => {
                dragged.current = item
                e.dataTransfer.effectAllowed = 'move'
                e.dataTransfer.setData('text/plain', event.id)
              } : undefined}
              onDragEnd={() => { dragged.current = undefined }}>
              <time>{clock(occurrence.occurrenceStartMs)}–{clock(occurrence.occurrenceEndMs)}</time> {event.title}
            </button>
          })}</div>
        </div>
      })}
    </div>
  </section>
}
