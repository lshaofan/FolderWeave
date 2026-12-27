import { invoke } from '@tauri-apps/api/core'

export type CalendarScope = { spaceId: string; revision: number }
export type CalendarRecurrence = { frequency: 'none' } | {
  frequency: 'daily' | 'weekly' | 'monthly'
  interval: number
  count?: number
  until_date?: string
}
export type LocalCalendarEvent = {
  id: string
  title: string
  description?: string
  allDay: boolean
  startMs: number
  endMs: number
  recurrence: CalendarRecurrence
  remindBeforeMinutes: number[]
  completed: boolean
}
export type CalendarOccurrence = {
  eventId: string
  occurrenceKey: string
  occurrenceStartMs: number
  occurrenceEndMs: number
}
export type CalendarReview = { id: string; projectId: string; title: string; scheduledAtMs: number }
export type CalendarHoliday = { date: string; name: string; kind: 'publicHoliday' | 'adjustedWorkday' | 'lunarFestival' | 'custom' }
export type CalendarRange = { rangeStartMs: number; rangeEndMs: number }
export type CalendarView = CalendarScope & {
  entries: { event: LocalCalendarEvent; occurrences: CalendarOccurrence[] }[]
  reviews: CalendarReview[]
  holidays?: CalendarHoliday[]
}
export type CalendarImport = { revision: number; events: LocalCalendarEvent[]; duplicates: number }
export type CalendarReminder = { deliveryKey: string; title: string; fireAtMs: number }

export async function readCalendar(session: string, spaceId: string, range: CalendarRange) {
  const reply = await invoke<CalendarView>('work_calendar_read', { version: 1, session, query: { spaceId, ...range } })
  if (!reply || reply.spaceId !== spaceId || !Number.isSafeInteger(reply.revision) ||
    !Array.isArray(reply.entries) || !Array.isArray(reply.reviews)) {
    throw { code: 'INVALID_CALENDAR_REPLY' }
  }
  return reply
}

export function saveCalendarEvent(session: string, scope: CalendarScope, event: LocalCalendarEvent) {
  return invoke<number>('work_calendar_save', { version: 1, session, scope, event })
}

export function previewCalendarImport(session: string, spaceId: string, text: string) {
  return invoke<CalendarImport>('work_calendar_import_preview', { version: 1, session, spaceId, text })
}

export function applyCalendarImport(session: string, scope: CalendarScope, text: string) {
  return invoke<number>('work_calendar_import_apply', { version: 1, session, scope, text })
}

export function applyCalendarHolidayPack(session: string, scope: CalendarScope, text: string) {
  return invoke<number>('work_calendar_holiday_apply', { version: 1, session, scope, text })
}

export function exportCalendar(session: string, scope: CalendarScope) {
  return invoke<{ fileName: string } | null>('work_calendar_export', { version: 1, session, scope })
}

export function readCalendarReminders(session: string, spaceId: string, missed: boolean) {
  return invoke<{ missed: boolean; items: CalendarReminder[] }>('work_calendar_reminders', {
    version: 1, session, spaceId, missed,
  })
}
