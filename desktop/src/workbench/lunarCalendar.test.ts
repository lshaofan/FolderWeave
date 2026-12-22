import { describe, expect, it } from 'vitest'
import {
  formatIsoDate,
  getGreeting,
  getLunarDayInfo,
  getMonthGrid,
  getNextHolidayCountdown,
  getWeekDays,
  parseIsoDate,
} from './lunarCalendar'

describe('lunarCalendar', () => {
  it('returns time-of-day greetings in Chinese and English across all 24 hours', () => {
    expect(getGreeting(0, 'zh')).toBe('夜深了')
    expect(getGreeting(4, 'zh')).toBe('夜深了')
    expect(getGreeting(5, 'zh')).toBe('早上好')
    expect(getGreeting(8, 'zh')).toBe('早上好')
    expect(getGreeting(9, 'zh')).toBe('上午好')
    expect(getGreeting(11, 'zh')).toBe('上午好')
    expect(getGreeting(12, 'zh')).toBe('中午好')
    expect(getGreeting(13, 'zh')).toBe('中午好')
    expect(getGreeting(14, 'zh')).toBe('下午好')
    expect(getGreeting(17, 'zh')).toBe('下午好')
    expect(getGreeting(18, 'zh')).toBe('晚上好')
    expect(getGreeting(22, 'zh')).toBe('晚上好')
    expect(getGreeting(23, 'zh')).toBe('夜深了')

    expect(getGreeting(2, 'en')).toBe('Late night')
    expect(getGreeting(7, 'en')).toBe('Good morning')
    expect(getGreeting(10, 'en')).toBe('Good morning')
    expect(getGreeting(12, 'en')).toBe('Good midday')
    expect(getGreeting(15, 'en')).toBe('Good afternoon')
    expect(getGreeting(20, 'en')).toBe('Good evening')
    expect(getGreeting(23, 'en')).toBe('Late night')
  })

  it('formats and parses ISO dates in local timezone without UTC drift', () => {
    const d = parseIsoDate('2026-12-21')
    expect(d.getFullYear()).toBe(2026)
    expect(d.getMonth()).toBe(11)
    expect(d.getDate()).toBe(21)
    expect(formatIsoDate(d)).toBe('2026-12-21')
    expect(formatIsoDate(new Date(2026, 0, 5))).toBe('2026-01-05')
    expect(Number.isNaN(parseIsoDate('not-a-date').getTime())).toBe(true)
  })

  it('computes accurate lunar dates and 24 solar terms offline', () => {
    const dec21 = getLunarDayInfo(parseIsoDate('2026-12-21'))
    expect(dec21).toEqual({
      lunarMonth: '冬月',
      lunarDay: '十三',
      lunarFull: '冬月十三',
      solarTerm: null,
      shortLabel: '十三',
      isSolarTerm: false,
    })

    const dec22 = getLunarDayInfo(parseIsoDate('2026-12-22'))
    expect(dec22).toEqual({
      lunarMonth: '冬月',
      lunarDay: '十四',
      lunarFull: '冬月十四',
      solarTerm: '冬至',
      shortLabel: '冬至',
      isSolarTerm: true,
    })

    // Spring Festivals 2025-2030 should all resolve to 正月初一
    for (const iso of [
      '2025-01-29',
      '2026-02-17',
      '2027-02-06',
      '2028-01-26',
      '2029-02-13',
      '2030-02-03',
    ]) {
      const info = getLunarDayInfo(parseIsoDate(iso))
      expect(info.lunarFull).toBe('正月初一')
      expect(info.shortLabel).toBe('正月')
    }

    // Leap month check: 2025-07-25 is 闰六月初一
    const leap = getLunarDayInfo(parseIsoDate('2025-07-25'))
    expect(leap.lunarMonth).toBe('闰六月')
    expect(leap.lunarDay).toBe('初一')
    expect(leap.lunarFull).toBe('闰六月初一')
    expect(leap.shortLabel).toBe('闰六月')

    // Out-of-table range degrades gracefully
    const outOfRange = getLunarDayInfo(new Date(2099, 0, 1))
    expect(outOfRange.lunarFull).toBe('')
  })

  it('computes offline 2025-2030 statutory holiday countdowns', () => {
    const fromDec22 = getNextHolidayCountdown(parseIsoDate('2026-12-22'))
    expect(fromDec22).toEqual({
      daysUntil: 10,
      name: '元旦',
      rangeText: '1月1日–1月3日',
      offDays: 3,
    })

    // Inside holiday range returns 0 days
    const onHoliday = getNextHolidayCountdown(parseIsoDate('2027-01-02'))
    expect(onHoliday?.name).toBe('元旦')
    expect(onHoliday?.daysUntil).toBe(0)

    // Right after New Year points to 2027 Spring Festival
    const afterNewYear = getNextHolidayCountdown(parseIsoDate('2027-01-04'))
    expect(afterNewYear?.name).toBe('春节')
    expect(afterNewYear?.daysUntil).toBe(32)

    // Past 2030 gracefully returns null
    expect(getNextHolidayCountdown(parseIsoDate('2030-10-08'))).toBeNull()
    expect(getNextHolidayCountdown(parseIsoDate('2031-01-01'))).toBeNull()
  })

  it('builds Monday-to-Sunday week cells for any anchor day', () => {
    const today = parseIsoDate('2026-12-21')
    const fromMon = getWeekDays(parseIsoDate('2026-12-21'), today)
    const fromSun = getWeekDays(parseIsoDate('2026-12-27'), today)

    expect(fromMon).toHaveLength(7)
    expect(fromMon.map(c => c.iso)).toEqual([
      '2026-12-21',
      '2026-12-22',
      '2026-12-23',
      '2026-12-24',
      '2026-12-25',
      '2026-12-26',
      '2026-12-27',
    ])
    expect(fromSun.map(c => c.iso)).toEqual(fromMon.map(c => c.iso))
    expect(fromMon.map(c => c.weekdayLabel)).toEqual([
      '周一',
      '周二',
      '周三',
      '周四',
      '周五',
      '周六',
      '周日',
    ])
    expect(fromMon[0]?.isToday).toBe(true)
    expect(fromMon[1]?.solarTerm).toBe('冬至')
    expect(fromMon[1]?.lunarShort).toBe('冬至')
    expect(fromMon[5]?.isWeekend).toBe(true)
    expect(fromMon[6]?.isWeekend).toBe(true)
    expect(fromMon[2]?.isWeekend).toBe(false)
  })

  it('builds a 42-day Monday-start month grid with accurate metadata', () => {
    const grid = getMonthGrid(2026, 11, parseIsoDate('2026-12-21'))
    expect(grid).toHaveLength(42)
    // Dec 1, 2026 is Tuesday -> Monday start is Nov 30, 2026
    expect(grid[0]?.iso).toBe('2026-11-30')
    expect(grid[0]?.inMonth).toBe(false)
    expect(grid[1]?.iso).toBe('2026-12-01')
    expect(grid[1]?.inMonth).toBe(true)
    expect(grid.filter(c => c.inMonth)).toHaveLength(31)

    const dec21 = grid.find(c => c.iso === '2026-12-21')
    const dec22 = grid.find(c => c.iso === '2026-12-22')
    expect(dec21?.isToday).toBe(true)
    expect(dec21?.lunarShort).toBe('十三')
    expect(dec22?.solarTerm).toBe('冬至')
    expect(dec22?.lunarShort).toBe('冬至')
  })
})
