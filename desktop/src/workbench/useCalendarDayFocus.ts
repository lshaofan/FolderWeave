import { useRef, useState, type KeyboardEvent } from 'react'
import { parseIsoDate, type CalendarCell } from './lunarCalendar'

const DAY_FORMATS = {
  zh: new Intl.DateTimeFormat('zh-CN', { dateStyle: 'full' }),
  en: new Intl.DateTimeFormat('en-US', { dateStyle: 'full' }),
}

const DAY_OFFSETS: Record<string, number | undefined> = {
  ArrowLeft: -1, ArrowRight: 1, ArrowUp: -7, ArrowDown: 7,
}

export function useCalendarDayFocus(cells: CalendarCell[], selectedIso: string, language: 'zh' | 'en') {
  const gridRef = useRef<HTMLDivElement>(null)
  const [focusedIso, setFocusedIso] = useState<string>()
  const tabStop = focusedIso && cells.some(cell => cell.iso === focusedIso) ? focusedIso : selectedIso

  function moveFocus(event: KeyboardEvent<HTMLButtonElement>, iso: string) {
    const offset = DAY_OFFSETS[event.key]
    if (offset === undefined || event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return
    event.preventDefault()
    const index = cells.findIndex(cell => cell.iso === iso)
    const target = cells[index + offset]
    if (target) {
      gridRef.current?.querySelector<HTMLButtonElement>(`[data-calendar-day="${target.iso}"]`)?.focus()
    }
  }

  function dayProps(cell: CalendarCell) {
    return {
      'data-calendar-day': cell.iso,
      'aria-label': DAY_FORMATS[language].format(parseIsoDate(cell.iso)),
      'aria-current': cell.isToday ? 'date' as const : undefined,
      'aria-pressed': cell.iso === selectedIso,
      tabIndex: cell.iso === tabStop ? 0 : -1,
      onFocus: () => setFocusedIso(cell.iso),
      onBlur: () => setFocusedIso(undefined),
      onKeyDown: (event: KeyboardEvent<HTMLButtonElement>) => moveFocus(event, cell.iso),
    }
  }

  return { gridRef, dayProps }
}
