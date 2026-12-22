/**
 * 100% 离线农历、二十四节气与 2025–2030 中国法定节假日倒计时引擎。
 * 零外部依赖、零网络请求，所有日期按本地时区计算。
 */

export type LunarDayInfo = {
  lunarMonth: string
  lunarDay: string
  lunarFull: string
  solarTerm: string | null
  shortLabel: string
  isSolarTerm: boolean
}

export type HolidayCountdown = {
  daysUntil: number
  name: string
  rangeText: string
  offDays: number
}

export type CalendarCell = {
  iso: string
  year: number
  monthIndex0: number
  day: number
  inMonth: boolean
  isToday: boolean
  isWeekend: boolean
  lunarShort: string
  solarTerm: string | null
  weekdayLabel: string
}

/**
 * 1900–2050 农历年份位压缩数据表（紫金山天文台标准表）：
 * - bit 0..3: 闰月月份（0 表示无闰月，1..12 表示闰几月）
 * - bit 4..15: 农历 12..1 月大小月标志（1=30天大月，0=29天小月；bit 15 对应正月）
 * - bit 16: 闰月大小标志（1=30天，0=29天）
 */
const LUNAR_INFO: readonly number[] = [
  0x04bd8, 0x04ae0, 0x0a570, 0x054d5, 0x0d260, 0x0d950, 0x16554, 0x056a0, 0x09ad0, 0x055d2, // 1900-1909
  0x04ae0, 0x0a5b6, 0x0a4d0, 0x0d250, 0x1d255, 0x0b540, 0x0d6a0, 0x0ada2, 0x095b0, 0x14977, // 1910-1919
  0x04970, 0x0a4b0, 0x0b4b5, 0x06a50, 0x06d40, 0x1ab54, 0x02b60, 0x09570, 0x052f2, 0x04970, // 1920-1929
  0x06566, 0x0d4a0, 0x0ea50, 0x06e95, 0x05ad0, 0x02b60, 0x186e3, 0x092e0, 0x1c8d7, 0x0c950, // 1930-1939
  0x0d4a0, 0x1d8a6, 0x0b550, 0x056a0, 0x1a5b4, 0x025d0, 0x092d0, 0x0d2b2, 0x0a950, 0x0b557, // 1940-1949
  0x06ca0, 0x0b550, 0x15355, 0x04da0, 0x0a5b0, 0x14573, 0x052b0, 0x0a9a8, 0x0e950, 0x06aa0, // 1950-1959
  0x0aea6, 0x0ab50, 0x04b60, 0x0aae4, 0x0a570, 0x05260, 0x0f263, 0x0d950, 0x05b57, 0x056a0, // 1960-1969
  0x096d0, 0x04dd5, 0x04ad0, 0x0a4d0, 0x0d4d4, 0x0d250, 0x0d558, 0x0b540, 0x0b6a0, 0x195a6, // 1970-1979
  0x095b0, 0x049b0, 0x0a974, 0x0a4b0, 0x0b27a, 0x06a50, 0x06d40, 0x0af46, 0x0ab60, 0x09570, // 1980-1989
  0x04af5, 0x04970, 0x064b0, 0x074a3, 0x0ea50, 0x06b58, 0x055c0, 0x0ab60, 0x096d5, 0x092e0, // 1990-1999
  0x0c960, 0x0d954, 0x0d4a0, 0x0da50, 0x07552, 0x056a0, 0x0abb7, 0x025d0, 0x092d0, 0x0cab5, // 2000-2009
  0x0a950, 0x0b4a0, 0x0baa4, 0x0ad50, 0x055d9, 0x04ba0, 0x0a5b0, 0x15176, 0x052b0, 0x0a930, // 2010-2019
  0x07954, 0x06aa0, 0x0ad50, 0x05b52, 0x04b60, 0x0a6e6, 0x0a4e0, 0x0d260, 0x0ea65, 0x0d530, // 2020-2029
  0x05aa0, 0x076a3, 0x096d0, 0x04afb, 0x04ad0, 0x0a4d0, 0x1d0b6, 0x0d250, 0x0d520, 0x0dd45, // 2030-2039
  0x0b5a0, 0x056d0, 0x055b2, 0x049b0, 0x0a577, 0x0a4b0, 0x0aa50, 0x1b255, 0x06d20, 0x0ada0, // 2040-2049
  0x14b63, // 2050
]

const MIN_LUNAR_YEAR = 1900
const MAX_LUNAR_YEAR = MIN_LUNAR_YEAR + LUNAR_INFO.length - 1
const LUNAR_BASE_UTC_MS = Date.UTC(1900, 0, 31)
const MS_PER_DAY = 86_400_000

const LUNAR_MONTH_NAMES: readonly string[] = [
  '正月', '二月', '三月', '四月', '五月', '六月',
  '七月', '八月', '九月', '十月', '冬月', '腊月',
]

const LUNAR_DAY_NAMES: readonly string[] = [
  '初一', '初二', '初三', '初四', '初五', '初六', '初七', '初八', '初九', '初十',
  '十一', '十二', '十三', '十四', '十五', '十六', '十七', '十八', '十九', '二十',
  '廿一', '廿二', '廿三', '廿四', '廿五', '廿六', '廿七', '廿八', '廿九', '三十',
]

const SOLAR_TERMS: readonly string[] = [
  '小寒', '大寒', '立春', '雨水', '惊蛰', '春分',
  '清明', '谷雨', '立夏', '小满', '芒种', '夏至',
  '小暑', '大暑', '立秋', '处暑', '白露', '秋分',
  '寒露', '霜降', '立冬', '小雪', '大雪', '冬至',
]

/** 二十四节气相对 1900-01-06 02:05（北京时间）的分钟偏移 */
const SOLAR_TERM_INFO: readonly number[] = [
  0, 21208, 42467, 63836, 85337, 107014, 128867, 150921,
  173149, 195551, 218072, 240693, 263343, 285989, 308563, 331033,
  353350, 375494, 397447, 419210, 440795, 462224, 483532, 504758,
]

const SOLAR_TERM_BASE_MS = Date.UTC(1900, 0, 6, 2, 5)
const TROPICAL_YEAR_MS = 31_556_925_974.7

const WEEKDAY_LABELS: readonly string[] = ['周日', '周一', '周二', '周三', '周四', '周五', '周六']

type StatutoryHoliday = {
  startDate: string
  endDate: string
  name: string
  rangeText: string
  offDays: number
}

/** 2025–2030 中国法定节假日离线静态表 */
const STATUTORY_HOLIDAYS: readonly StatutoryHoliday[] = [
  // 2025
  { startDate: '2025-01-01', endDate: '2025-01-01', name: '元旦', rangeText: '1月1日', offDays: 1 },
  { startDate: '2025-01-28', endDate: '2025-02-04', name: '春节', rangeText: '1月28日–2月4日', offDays: 8 },
  { startDate: '2025-04-04', endDate: '2025-04-06', name: '清明节', rangeText: '4月4日–4月6日', offDays: 3 },
  { startDate: '2025-05-01', endDate: '2025-05-05', name: '劳动节', rangeText: '5月1日–5月5日', offDays: 5 },
  { startDate: '2025-05-31', endDate: '2025-06-02', name: '端午节', rangeText: '5月31日–6月2日', offDays: 3 },
  { startDate: '2025-10-01', endDate: '2025-10-08', name: '国庆节·中秋节', rangeText: '10月1日–10月8日', offDays: 8 },
  // 2026
  { startDate: '2026-01-01', endDate: '2026-01-03', name: '元旦', rangeText: '1月1日–1月3日', offDays: 3 },
  { startDate: '2026-02-15', endDate: '2026-02-23', name: '春节', rangeText: '2月15日–2月23日', offDays: 9 },
  { startDate: '2026-04-04', endDate: '2026-04-06', name: '清明节', rangeText: '4月4日–4月6日', offDays: 3 },
  { startDate: '2026-05-01', endDate: '2026-05-05', name: '劳动节', rangeText: '5月1日–5月5日', offDays: 5 },
  { startDate: '2026-06-19', endDate: '2026-06-21', name: '端午节', rangeText: '6月19日–6月21日', offDays: 3 },
  { startDate: '2026-09-25', endDate: '2026-09-27', name: '中秋节', rangeText: '9月25日–9月27日', offDays: 3 },
  { startDate: '2026-10-01', endDate: '2026-10-07', name: '国庆节', rangeText: '10月1日–10月7日', offDays: 7 },
  // 2027
  { startDate: '2027-01-01', endDate: '2027-01-03', name: '元旦', rangeText: '1月1日–1月3日', offDays: 3 },
  { startDate: '2027-02-05', endDate: '2027-02-12', name: '春节', rangeText: '2月5日–2月12日', offDays: 8 },
  { startDate: '2027-04-03', endDate: '2027-04-05', name: '清明节', rangeText: '4月3日–4月5日', offDays: 3 },
  { startDate: '2027-05-01', endDate: '2027-05-05', name: '劳动节', rangeText: '5月1日–5月5日', offDays: 5 },
  { startDate: '2027-06-09', endDate: '2027-06-11', name: '端午节', rangeText: '6月9日–6月11日', offDays: 3 },
  { startDate: '2027-09-15', endDate: '2027-09-17', name: '中秋节', rangeText: '9月15日–9月17日', offDays: 3 },
  { startDate: '2027-10-01', endDate: '2027-10-07', name: '国庆节', rangeText: '10月1日–10月7日', offDays: 7 },
  // 2028
  { startDate: '2028-01-01', endDate: '2028-01-03', name: '元旦', rangeText: '1月1日–1月3日', offDays: 3 },
  { startDate: '2028-01-25', endDate: '2028-02-01', name: '春节', rangeText: '1月25日–2月1日', offDays: 8 },
  { startDate: '2028-04-02', endDate: '2028-04-04', name: '清明节', rangeText: '4月2日–4月4日', offDays: 3 },
  { startDate: '2028-05-01', endDate: '2028-05-05', name: '劳动节', rangeText: '5月1日–5月5日', offDays: 5 },
  { startDate: '2028-05-27', endDate: '2028-05-29', name: '端午节', rangeText: '5月27日–5月29日', offDays: 3 },
  { startDate: '2028-10-01', endDate: '2028-10-08', name: '国庆节·中秋节', rangeText: '10月1日–10月8日', offDays: 8 },
  // 2029
  { startDate: '2029-01-01', endDate: '2029-01-03', name: '元旦', rangeText: '1月1日–1月3日', offDays: 3 },
  { startDate: '2029-02-12', endDate: '2029-02-19', name: '春节', rangeText: '2月12日–2月19日', offDays: 8 },
  { startDate: '2029-04-04', endDate: '2029-04-06', name: '清明节', rangeText: '4月4日–4月6日', offDays: 3 },
  { startDate: '2029-05-01', endDate: '2029-05-05', name: '劳动节', rangeText: '5月1日–5月5日', offDays: 5 },
  { startDate: '2029-06-16', endDate: '2029-06-18', name: '端午节', rangeText: '6月16日–6月18日', offDays: 3 },
  { startDate: '2029-09-22', endDate: '2029-09-24', name: '中秋节', rangeText: '9月22日–9月24日', offDays: 3 },
  { startDate: '2029-10-01', endDate: '2029-10-07', name: '国庆节', rangeText: '10月1日–10月7日', offDays: 7 },
  // 2030
  { startDate: '2030-01-01', endDate: '2030-01-03', name: '元旦', rangeText: '1月1日–1月3日', offDays: 3 },
  { startDate: '2030-02-02', endDate: '2030-02-09', name: '春节', rangeText: '2月2日–2月9日', offDays: 8 },
  { startDate: '2030-04-05', endDate: '2030-04-07', name: '清明节', rangeText: '4月5日–4月7日', offDays: 3 },
  { startDate: '2030-05-01', endDate: '2030-05-05', name: '劳动节', rangeText: '5月1日–5月5日', offDays: 5 },
  { startDate: '2030-06-05', endDate: '2030-06-07', name: '端午节', rangeText: '6月5日–6月7日', offDays: 3 },
  { startDate: '2030-09-12', endDate: '2030-09-14', name: '中秋节', rangeText: '9月12日–9月14日', offDays: 3 },
  { startDate: '2030-10-01', endDate: '2030-10-07', name: '国庆节', rangeText: '10月1日–10月7日', offDays: 7 },
]

function pad2(n: number): string {
  return n < 10 ? `0${n}` : String(n)
}

function lunarYearInfo(year: number): number {
  return LUNAR_INFO[year - MIN_LUNAR_YEAR] ?? 0
}

function lunarLeapMonth(year: number): number {
  return lunarYearInfo(year) & 0xf
}

function lunarLeapDays(year: number): number {
  if (lunarLeapMonth(year) === 0) return 0
  return (lunarYearInfo(year) & 0x10000) !== 0 ? 30 : 29
}

function lunarMonthDays(year: number, month: number): number {
  return (lunarYearInfo(year) & (0x10000 >> month)) !== 0 ? 30 : 29
}

function lunarYearDays(year: number): number {
  const info = lunarYearInfo(year)
  let sum = 348
  for (let mask = 0x8000; mask > 0x8; mask >>= 1) {
    if ((info & mask) !== 0) sum += 1
  }
  return sum + lunarLeapDays(year)
}

function getSolarTermForDate(year: number, month1: number, day: number): string | null {
  const firstIdx = (month1 - 1) * 2
  const secondIdx = firstIdx + 1
  for (const idx of [firstIdx, secondIdx]) {
    const minutes = SOLAR_TERM_INFO[idx]
    if (minutes === undefined) continue
    const termDate = new Date(SOLAR_TERM_BASE_MS + TROPICAL_YEAR_MS * (year - 1900) + minutes * 60_000)
    if (termDate.getUTCMonth() + 1 === month1 && termDate.getUTCDate() === day) {
      return SOLAR_TERMS[idx] ?? null
    }
  }
  return null
}

function diffCalendarDays(fromIso: string, toIso: string): number {
  const from = parseIsoDate(fromIso)
  const to = parseIsoDate(toIso)
  const fromUtc = Date.UTC(from.getFullYear(), from.getMonth(), from.getDate())
  const toUtc = Date.UTC(to.getFullYear(), to.getMonth(), to.getDate())
  return Math.round((toUtc - fromUtc) / MS_PER_DAY)
}

/** 按时段返回中英文问候语 */
export function getGreeting(hour: number, lang: 'zh' | 'en'): string {
  const normalized = Number.isFinite(hour) ? ((Math.floor(hour) % 24) + 24) % 24 : 9
  if (normalized <= 4 || normalized === 23) {
    return lang === 'zh' ? '夜深了' : 'Late night'
  }
  if (normalized <= 8) {
    return lang === 'zh' ? '早上好' : 'Good morning'
  }
  if (normalized <= 11) {
    return lang === 'zh' ? '上午好' : 'Good morning'
  }
  if (normalized <= 13) {
    return lang === 'zh' ? '中午好' : 'Good midday'
  }
  if (normalized <= 17) {
    return lang === 'zh' ? '下午好' : 'Good afternoon'
  }
  return lang === 'zh' ? '晚上好' : 'Good evening'
}

/** 将 Date 格式化为本地时区 YYYY-MM-DD */
export function formatIsoDate(date: Date): string {
  return `${date.getFullYear()}-${pad2(date.getMonth() + 1)}-${pad2(date.getDate())}`
}

/** 将 YYYY-MM-DD 解析为本地时区午夜 Date */
export function parseIsoDate(iso: string): Date {
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(iso.trim())
  if (!match) {
    return new Date(NaN)
  }
  const year = Number(match[1])
  const month = Number(match[2])
  const day = Number(match[3])
  return new Date(year, month - 1, day)
}

/** 计算指定公历日期的农历信息与二十四节气（支持 1900–2050，精确覆盖 2000–2050） */
export function getLunarDayInfo(date: Date): LunarDayInfo {
  const year = date.getFullYear()
  const month1 = date.getMonth() + 1
  const day = date.getDate()
  const solarTerm = getSolarTermForDate(year, month1, day)

  const targetUtc = Date.UTC(year, month1 - 1, day)
  let offset = Math.round((targetUtc - LUNAR_BASE_UTC_MS) / MS_PER_DAY)

  if (offset < 0 || year < MIN_LUNAR_YEAR || year > MAX_LUNAR_YEAR) {
    const fallbackLabel = solarTerm ?? ''
    return {
      lunarMonth: '',
      lunarDay: '',
      lunarFull: '',
      solarTerm,
      shortLabel: fallbackLabel,
      isSolarTerm: solarTerm !== null,
    }
  }

  let lunarYear = MIN_LUNAR_YEAR
  for (; lunarYear <= MAX_LUNAR_YEAR; lunarYear++) {
    const daysInYear = lunarYearDays(lunarYear)
    if (offset < daysInYear) break
    offset -= daysInYear
  }

  if (lunarYear > MAX_LUNAR_YEAR) {
    const fallbackLabel = solarTerm ?? ''
    return {
      lunarMonth: '',
      lunarDay: '',
      lunarFull: '',
      solarTerm,
      shortLabel: fallbackLabel,
      isSolarTerm: solarTerm !== null,
    }
  }

  const leap = lunarLeapMonth(lunarYear)
  let lunarMonthNum = 12
  let isLeap = false
  let lunarDayNum = 1

  for (let m = 1; m <= 12; m++) {
    const regularDays = lunarMonthDays(lunarYear, m)
    if (offset < regularDays) {
      lunarMonthNum = m
      isLeap = false
      lunarDayNum = offset + 1
      break
    }
    offset -= regularDays

    if (leap === m) {
      const lDays = lunarLeapDays(lunarYear)
      if (offset < lDays) {
        lunarMonthNum = m
        isLeap = true
        lunarDayNum = offset + 1
        break
      }
      offset -= lDays
    }
  }

  const baseMonthName = LUNAR_MONTH_NAMES[lunarMonthNum - 1] ?? ''
  const lunarMonth = isLeap ? `闰${baseMonthName}` : baseMonthName
  const lunarDay = LUNAR_DAY_NAMES[lunarDayNum - 1] ?? ''
  const lunarFull = `${lunarMonth}${lunarDay}`
  const shortLabel = solarTerm ?? (lunarDay === '初一' ? lunarMonth : lunarDay)

  return {
    lunarMonth,
    lunarDay,
    lunarFull,
    solarTerm,
    shortLabel,
    isSolarTerm: solarTerm !== null,
  }
}

/** 获取距离下一个法定节假日的离线倒计时（2025–2030） */
export function getNextHolidayCountdown(date: Date): HolidayCountdown | null {
  if (date.getFullYear() > 2030) return null
  const todayIso = formatIsoDate(date)
  for (const holiday of STATUTORY_HOLIDAYS) {
    if (holiday.endDate >= todayIso) {
      const rawDiff = diffCalendarDays(todayIso, holiday.startDate)
      return {
        daysUntil: Math.max(0, rawDiff),
        name: holiday.name,
        rangeText: holiday.rangeText,
        offDays: holiday.offDays,
      }
    }
  }
  return null
}

function buildCalendarCell(cellDate: Date, inMonth: boolean, todayIso: string): CalendarCell {
  const iso = formatIsoDate(cellDate)
  const dow = cellDate.getDay()
  const lunar = getLunarDayInfo(cellDate)
  return {
    iso,
    year: cellDate.getFullYear(),
    monthIndex0: cellDate.getMonth(),
    day: cellDate.getDate(),
    inMonth,
    isToday: iso === todayIso,
    isWeekend: dow === 0 || dow === 6,
    lunarShort: lunar.shortLabel,
    solarTerm: lunar.solarTerm,
    weekdayLabel: WEEKDAY_LABELS[dow] ?? '',
  }
}

/** 返回包含 anchorDate 的周一至周日 7 天单元格 */
export function getWeekDays(anchorDate: Date, today: Date = new Date()): CalendarCell[] {
  const todayIso = formatIsoDate(today)
  const anchorMonth = anchorDate.getMonth()
  const anchorYear = anchorDate.getFullYear()
  const dow = anchorDate.getDay()
  const offsetToMonday = dow === 0 ? -6 : 1 - dow
  const startDay = anchorDate.getDate() + offsetToMonday

  const cells: CalendarCell[] = []
  for (let i = 0; i < 7; i++) {
    const d = new Date(anchorYear, anchorMonth, startDay + i)
    const inMonth = d.getFullYear() === anchorYear && d.getMonth() === anchorMonth
    cells.push(buildCalendarCell(d, inMonth, todayIso))
  }
  return cells
}

/** 返回以周一为首列的 42 天月视图网格 */
export function getMonthGrid(
  year: number,
  monthIndex0: number,
  today: Date = new Date(),
): CalendarCell[] {
  const todayIso = formatIsoDate(today)
  const firstOfMonth = new Date(year, monthIndex0, 1)
  const dow = firstOfMonth.getDay()
  const leadDays = dow === 0 ? 6 : dow - 1

  const cells: CalendarCell[] = []
  for (let i = 0; i < 42; i++) {
    const d = new Date(year, monthIndex0, 1 - leadDays + i)
    const inMonth = d.getFullYear() === year && d.getMonth() === monthIndex0
    cells.push(buildCalendarCell(d, inMonth, todayIso))
  }
  return cells
}
