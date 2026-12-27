export const PLATFORM_RELEASE_CONTRACT = 'folderweave.platform-release.v1' as const

export const PLATFORM_RELEASE_SCOPE = [
  'I01',
  'I02',
  'I03',
  'I04',
  'I05',
  'I06',
  'I07',
  'I08',
  'I09',
  'J02',
  'J03',
  'J04',
  'J05',
  'J06',
  'J07',
] as const

export const GLOBAL_SHORTCUT_ACTIONS = [
  'summon_window',
  'quick_search',
  'quick_todo',
  'quick_note',
  'inbox',
] as const
export type GlobalShortcutAction = (typeof GLOBAL_SHORTCUT_ACTIONS)[number]

export const CONTEXT_MENU_PLATFORMS = ['windows_explorer', 'macos_finder'] as const
export type ContextMenuPlatform = (typeof CONTEXT_MENU_PLATFORMS)[number]

export const CONTEXT_MENU_ACTIONS = ['open', 'preview', 'collect_to_inbox'] as const
export type ContextMenuAction = (typeof CONTEXT_MENU_ACTIONS)[number]

export const THEME_IDS = ['su_bai', 'mo_ye', 'zhi_mo', 'song_qing'] as const
export type ThemeId = (typeof THEME_IDS)[number]

export const DENSITY_MODES = ['compact', 'comfortable', 'relaxed'] as const
export type DensityMode = (typeof DENSITY_MODES)[number]

export const DIAGNOSTIC_REDACTED_CATEGORIES = [
  'file_names',
  'absolute_paths',
  'file_body',
  'personal_info',
  'credentials',
] as const
export type DiagnosticRedactedCategory = (typeof DIAGNOSTIC_REDACTED_CATEGORIES)[number]

export const DIAGNOSTIC_SECTIONS = [
  'environment',
  'preview_engines',
  'database',
  'tasks',
  'index_health',
] as const
export type DiagnosticSection = (typeof DIAGNOSTIC_SECTIONS)[number]

export const PLATFORM_RELEASE_DEFAULTS = {
  contract: PLATFORM_RELEASE_CONTRACT,
  scope: PLATFORM_RELEASE_SCOPE,
  globalShortcuts: {
    defaultEnabled: false,
    actions: GLOBAL_SHORTCUT_ACTIONS,
    conflictRecoverable: true as const,
    releaseOnDisable: true as const,
    logUnrelatedKeys: false as const,
  },
  contextMenu: {
    defaultEnabled: false,
    platforms: CONTEXT_MENU_PLATFORMS,
    actions: CONTEXT_MENU_ACTIONS,
    reuseInstance: true as const,
    zeroResidueOnDisableOrUninstall: true as const,
    bypassDeniedPermission: false as const,
  },
  themesAndDensity: {
    themes: THEME_IDS,
    followSystem: true,
    densities: DENSITY_MODES,
    supportsHighContrast: true as const,
    supportsReducedMotion: true as const,
    themePackageExtension: '.fwtheme' as const,
    forbidScriptsAndExternalLinks: true as const,
  },
  diagnostics: {
    autoUpload: false as const,
    previewBeforeExport: true as const,
    redactedByDefault: DIAGNOSTIC_REDACTED_CATEGORIES,
    sections: DIAGNOSTIC_SECTIONS,
  },
  offlineUpgrade: {
    networkCheck: false as const,
    manualLocalPackageOnly: true as const,
    verifyChecksum: true as const,
    warnIrreversibleMigration: true as const,
    stopOnCorruptOrIncompatible: true as const,
    rollbackOnFailure: true as const,
  },
  reservedCapabilities: {
    localAi: {
      defaultEnabled: false,
      onlineModelCallAllowed: false as const,
      silentModelDownloadAllowed: false as const,
      worksWithoutRuntime: true as const,
    },
    geography: {
      saveCoordinatesAllowed: true as const,
      onlineBasemapAllowed: false as const,
      gpsHiddenByDefault: true,
    },
    mobileCompanion: {
      desktopPathInExchangeAllowed: false as const,
      mobileCodeMixedIntoDesktop: false as const,
      worksWithoutCompanion: true as const,
    },
  },
  redLines: {
    zeroActiveNetworking: true as const,
    zeroTelemetry: true as const,
    zeroLanDiscovery: true as const,
    gitPermanentlyReadOnly: true as const,
    defaultOrganizeDoesNotModifyOriginals: true as const,
    c06PlanBSnapshotGuardRequired: true as const,
  },
} as const

// ---------- I01: Global Shortcuts ----------

export type ShortcutBinding = {
  action: GlobalShortcutAction
  combo: string
  fallbackCombo: string
  registered: boolean
}

export type GlobalShortcutsState = {
  enabled: boolean
  bindings: ShortcutBinding[]
  conflictRecoverable: true
  releaseOnDisable: true
  logUnrelatedKeys: false
  osReservedCombos: string[]
}

export type ShortcutConflict = {
  kind: 'duplicate_binding' | 'os_reserved'
  action: GlobalShortcutAction
  combo: string
  conflictingAction?: GlobalShortcutAction
}

export const DEFAULT_OS_RESERVED_COMBOS: readonly string[] = [
  'Cmd+Tab',
  'Cmd+Q',
  'Alt+F4',
  'Ctrl+Alt+Delete',
] as const

export function normalizeShortcutCombo(raw: string): string {
  return raw
    .split('+')
    .map((part) => part.trim().toLowerCase())
    .filter(Boolean)
    .join('+')
}

export function detectShortcutConflict(
  bindings: readonly ShortcutBinding[],
  action: GlobalShortcutAction,
  candidateCombo: string,
  osReservedCombos: readonly string[] = DEFAULT_OS_RESERVED_COMBOS,
): ShortcutConflict | null {
  const normalized = normalizeShortcutCombo(candidateCombo)
  if (!normalized) return null

  const reservedMatch = osReservedCombos.find(
    (reserved) => normalizeShortcutCombo(reserved) === normalized,
  )
  if (reservedMatch) {
    return {
      kind: 'os_reserved',
      action,
      combo: candidateCombo.trim(),
    }
  }

  const duplicate = bindings.find(
    (entry) => entry.action !== action && normalizeShortcutCombo(entry.combo) === normalized,
  )
  if (duplicate) {
    return {
      kind: 'duplicate_binding',
      action,
      combo: candidateCombo.trim(),
      conflictingAction: duplicate.action,
    }
  }

  return null
}

export function setGlobalShortcutsEnabled(
  state: GlobalShortcutsState,
  enabled: boolean,
): GlobalShortcutsState {
  if (!enabled) {
    return {
      ...state,
      enabled: false,
      bindings: state.bindings.map((binding) => ({
        ...binding,
        registered: false,
      })),
    }
  }

  return {
    ...state,
    enabled: true,
    bindings: state.bindings.map((binding) => {
      const conflict = detectShortcutConflict(
        state.bindings,
        binding.action,
        binding.combo,
        state.osReservedCombos,
      )
      return {
        ...binding,
        registered: conflict === null && normalizeShortcutCombo(binding.combo).length > 0,
      }
    }),
  }
}

export function updateShortcutBinding(
  state: GlobalShortcutsState,
  action: GlobalShortcutAction,
  nextCombo: string,
): GlobalShortcutsState {
  const updatedBindings = state.bindings.map((binding) =>
    binding.action === action ? { ...binding, combo: nextCombo } : binding,
  )
  return setGlobalShortcutsEnabled({ ...state, bindings: updatedBindings }, state.enabled)
}

export function resetShortcutBinding(
  state: GlobalShortcutsState,
  action: GlobalShortcutAction,
): GlobalShortcutsState {
  const target = state.bindings.find((binding) => binding.action === action)
  if (!target) return state
  return updateShortcutBinding(state, action, target.fallbackCombo)
}

export function createDefaultGlobalShortcutsState(): GlobalShortcutsState {
  return {
    enabled: false,
    conflictRecoverable: true,
    releaseOnDisable: true,
    logUnrelatedKeys: false,
    osReservedCombos: [...DEFAULT_OS_RESERVED_COMBOS],
    bindings: [
      {
        action: 'summon_window',
        combo: 'Alt+Shift+W',
        fallbackCombo: 'Alt+Shift+W',
        registered: false,
      },
      {
        action: 'quick_search',
        combo: 'Alt+Shift+K',
        fallbackCombo: 'Alt+Shift+K',
        registered: false,
      },
      {
        action: 'quick_todo',
        combo: 'Alt+Shift+T',
        fallbackCombo: 'Alt+Shift+T',
        registered: false,
      },
      {
        action: 'quick_note',
        combo: 'Alt+Shift+N',
        fallbackCombo: 'Alt+Shift+N',
        registered: false,
      },
      {
        action: 'inbox',
        combo: 'Alt+Shift+I',
        fallbackCombo: 'Alt+Shift+I',
        registered: false,
      },
    ],
  }
}

// ---------- I02: System Context Menu ----------

export type ContextMenuPermissionState = 'not_requested' | 'granted' | 'denied'

export type ContextMenuPlatformStatus = {
  platform: ContextMenuPlatform
  enabled: boolean
  permission: ContextMenuPermissionState
  registeredActions: ContextMenuAction[]
  residuePresent: boolean
}

export type ContextMenuState = {
  enabled: boolean
  platforms: ContextMenuPlatformStatus[]
  actions: ContextMenuAction[]
  reuseInstance: true
  zeroResidueOnDisableOrUninstall: true
  bypassDeniedPermission: false
}

export function setContextMenuEnabled(
  state: ContextMenuState,
  enabled: boolean,
): ContextMenuState {
  if (!enabled) {
    return {
      ...state,
      enabled: false,
      platforms: state.platforms.map((platform) => ({
        ...platform,
        enabled: false,
        registeredActions: [],
        residuePresent: false,
      })),
    }
  }

  return {
    ...state,
    enabled: true,
    platforms: state.platforms.map((platform) => {
      const canRegister = platform.permission === 'granted'
      return {
        ...platform,
        enabled: canRegister,
        registeredActions: canRegister ? [...state.actions] : [],
        residuePresent: false,
      }
    }),
  }
}

export function setContextMenuPermission(
  state: ContextMenuState,
  platformId: ContextMenuPlatform,
  permission: ContextMenuPermissionState,
): ContextMenuState {
  const updatedPlatforms = state.platforms.map((platform) => {
    if (platform.platform !== platformId) return platform
    const canRegister = state.enabled && permission === 'granted'
    return {
      ...platform,
      permission,
      enabled: canRegister,
      registeredActions: canRegister ? [...state.actions] : [],
      residuePresent: false,
    }
  })

  return {
    ...state,
    platforms: updatedPlatforms,
  }
}

export function createDefaultContextMenuState(): ContextMenuState {
  return {
    enabled: false,
    actions: [...CONTEXT_MENU_ACTIONS],
    reuseInstance: true,
    zeroResidueOnDisableOrUninstall: true,
    bypassDeniedPermission: false,
    platforms: [
      {
        platform: 'windows_explorer',
        enabled: false,
        permission: 'granted',
        registeredActions: [],
        residuePresent: false,
      },
      {
        platform: 'macos_finder',
        enabled: false,
        permission: 'not_requested',
        registeredActions: [],
        residuePresent: false,
      },
    ],
  }
}

// ---------- I03: Themes, Density & .fwtheme Validator ----------

export type ThemePreferencesState = {
  activeTheme: ThemeId
  followSystem: boolean
  density: DensityMode
  highContrast: boolean
  reducedMotion: boolean
  installedThemeName: string | null
}

export type ThemeChange = (patch: Partial<ThemePreferencesState>) => void

export type ThemePackageViolation =
  | 'invalid_extension'
  | 'invalid_json'
  | 'invalid_format'
  | 'unsupported_schema_version'
  | 'missing_tokens'
  | 'invalid_token_key'
  | 'invalid_token_value'
  | 'forbidden_script'
  | 'forbidden_html_tag'
  | 'forbidden_javascript_uri'
  | 'forbidden_data_uri'
  | 'forbidden_external_url'
  | 'forbidden_protocol_relative_url'
  | 'forbidden_css_url'
  | 'forbidden_css_import'
  | 'forbidden_css_expression'

export type ThemePackageValidationResult = {
  valid: boolean
  name: string | null
  tokenCount: number
  violations: ThemePackageViolation[]
  matchedPatterns: string[]
}

const FORBIDDEN_THEME_PATTERNS: ReadonlyArray<{
  violation: ThemePackageViolation
  label: string
  pattern: RegExp
}> = [
  { violation: 'forbidden_script', label: '<script>', pattern: /<\s*\/?\s*script\b/i },
  { violation: 'forbidden_html_tag', label: '<html-tag>', pattern: /<\/?[a-z][^>]*>/i },
  {
    violation: 'forbidden_javascript_uri',
    label: 'javascript:',
    pattern: /javascript\s*:/i,
  },
  {
    violation: 'forbidden_data_uri',
    label: 'data:',
    pattern: /\bdata\s*:/i,
  },
  {
    violation: 'forbidden_external_url',
    label: 'http:// / https://',
    pattern: /https?:\/\//i,
  },
  {
    violation: 'forbidden_protocol_relative_url',
    label: '//external',
    pattern: /(?:^|[\s"'(:])\/\/[a-z0-9.-]+/i,
  },
  { violation: 'forbidden_css_url', label: 'url(', pattern: /\burl\s*\(/i },
  { violation: 'forbidden_css_import', label: '@import', pattern: /@import\b/i },
  {
    violation: 'forbidden_css_expression',
    label: 'expression(',
    pattern: /\bexpression\s*\(/i,
  },
]

const SAFE_THEME_TOKEN_VALUE = /^[A-Za-z0-9#(),.%\s+\-_'"]{1,120}$/

function scanForbiddenThemeText(
  text: string,
  violations: Set<ThemePackageViolation>,
  matchedPatterns: Set<string>,
) {
  for (const rule of FORBIDDEN_THEME_PATTERNS) {
    if (rule.pattern.test(text)) {
      violations.add(rule.violation)
      matchedPatterns.add(rule.label)
    }
  }
}

export function validateThemePackage(
  fileName: string,
  rawContent: string,
): ThemePackageValidationResult {
  const violations = new Set<ThemePackageViolation>()
  const matchedPatterns = new Set<string>()

  const trimmedName = fileName.trim()
  if (!trimmedName.toLowerCase().endsWith(PLATFORM_RELEASE_DEFAULTS.themesAndDensity.themePackageExtension)) {
    violations.add('invalid_extension')
  }

  scanForbiddenThemeText(rawContent, violations, matchedPatterns)

  let parsed: unknown = null
  try {
    parsed = JSON.parse(rawContent)
  } catch {
    violations.add('invalid_json')
  }

  let themeName: string | null = null
  let tokenCount = 0

  if (parsed !== null && typeof parsed === 'object' && !Array.isArray(parsed)) {
    const record = parsed as Record<string, unknown>
    if (record.format !== 'folderweave.theme') {
      violations.add('invalid_format')
    }
    if (record.schemaVersion !== 1) {
      violations.add('unsupported_schema_version')
    }
    if (typeof record.name === 'string' && record.name.trim()) {
      themeName = record.name.trim()
      scanForbiddenThemeText(themeName, violations, matchedPatterns)
    }

    const tokens = record.tokens
    if (tokens && typeof tokens === 'object' && !Array.isArray(tokens)) {
      const entries = Object.entries(tokens as Record<string, unknown>)
      if (entries.length === 0) {
        violations.add('missing_tokens')
      } else {
        for (const [key, value] of entries) {
          if (!/^--[a-z0-9-]+$/i.test(key) || typeof value !== 'string') {
            violations.add('invalid_token_key')
            continue
          }
          scanForbiddenThemeText(key, violations, matchedPatterns)
          scanForbiddenThemeText(value, violations, matchedPatterns)
          if (!SAFE_THEME_TOKEN_VALUE.test(value.trim())) {
            violations.add('invalid_token_value')
          }
          tokenCount += 1
        }
      }
    } else {
      violations.add('missing_tokens')
    }
  } else if (!violations.has('invalid_json')) {
    violations.add('missing_tokens')
  }

  return {
    valid: violations.size === 0,
    name: themeName,
    tokenCount,
    violations: Array.from(violations),
    matchedPatterns: Array.from(matchedPatterns),
  }
}

export const SAMPLE_VALID_FWTHEME_NAME = 'song-qing-studio.fwtheme'
export const SAMPLE_VALID_FWTHEME_JSON = JSON.stringify(
  {
    format: 'folderweave.theme',
    name: '松青工作室（无脚本变量包）',
    schemaVersion: 1,
    baseTheme: 'song_qing',
    tokens: {
      '--surface': 'Canvas',
      '--accent': 'Highlight',
      '--line': 'GrayText',
    },
  },
  null,
  2,
)

export const SAMPLE_MALICIOUS_FWTHEME_NAME = 'untrusted-theme.fwtheme'
export const SAMPLE_MALICIOUS_FWTHEME_JSON = JSON.stringify(
  {
    format: 'folderweave.theme',
    name: '恶意注入测试包',
    schemaVersion: 1,
    tokens: {
      '--surface': 'url(https://evil.example/track.png)',
      '--accent': 'expression(alert(1))',
      '--custom-css': '@import "http://evil.example/x.css"; javascript:void(0)',
      '--injected': '<script>document.title="x"</script>',
    },
  },
  null,
  2,
)

export function createDefaultThemePreferences(): ThemePreferencesState {
  return {
    activeTheme: 'su_bai',
    followSystem: true,
    density: 'comfortable',
    highContrast: false,
    reducedMotion: false,
    installedThemeName: null,
  }
}

// ---------- I04: Redacted Diagnostics ----------

export type DiagnosticSectionReport = {
  section: DiagnosticSection
  status: 'healthy' | 'degraded'
  summaryZh: string
  summaryEn: string
  metrics: Record<string, string | number>
}

export type DiagnosticState = {
  autoUpload: false
  previewBeforeExport: true
  redactedByDefault: DiagnosticRedactedCategory[]
  sections: DiagnosticSectionReport[]
}

export type RedactedDiagnosticResult = {
  redactedText: string
  redactionCounts: Record<DiagnosticRedactedCategory, number>
  totalRedactions: number
  hasRemainingSensitivePatterns: boolean
}

const REDACTED_MARKER = '[REDACTED]'

export function redactDiagnosticPayload(raw: string): RedactedDiagnosticResult {
  const counts: Record<DiagnosticRedactedCategory, number> = {
    file_names: 0,
    absolute_paths: 0,
    file_body: 0,
    personal_info: 0,
    credentials: 0,
  }

  let output = raw

  // 1. Credentials (key=value secrets, Bearer tokens, known API token prefixes)
  output = output.replace(
    /\b(password|passwd|pwd|token|api[_-]?key|secret|access[_-]?key|private[_-]?key|authorization)\s*([:=])\s*(?:"[^"]*"|'[^']*'|[^\s,;]+)/gi,
    (_match, key: string, sep: string) => {
      counts.credentials += 1
      return `${key}${sep}${REDACTED_MARKER}`
    },
  )
  output = output.replace(/\bBearer\s+[A-Za-z0-9._\-+/=]{6,}/gi, () => {
    counts.credentials += 1
    return `Bearer ${REDACTED_MARKER}`
  })
  output = output.replace(/\b(?:sk-|ghp_|fwk_|pat_)[A-Za-z0-9_-]{6,}\b/g, () => {
    counts.credentials += 1
    return REDACTED_MARKER
  })

  // 2. File body snippets
  output = output.replace(/<<<BODY[\s\S]*?BODY>>>/g, () => {
    counts.file_body += 1
    return REDACTED_MARKER
  })
  output = output.replace(
    /\b(file_body|body|snippet|content|excerpt)\s*([:=])\s*(?:"[^"]*"|'[^']*'|[^\n]+)/gi,
    (_match, key: string, sep: string) => {
      counts.file_body += 1
      return `${key}${sep}${REDACTED_MARKER}`
    },
  )

  // 3. Personal info (emails & phone numbers)
  output = output.replace(/\b[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}\b/g, () => {
    counts.personal_info += 1
    return REDACTED_MARKER
  })
  output = output.replace(
    /(?:\+?\d{1,3}[\s-])?(?:\b1[3-9]\d{9}\b|\(?\d{3}\)?[\s.-]\d{3}[\s.-]\d{4}\b)/g,
    () => {
      counts.personal_info += 1
      return REDACTED_MARKER
    },
  )

  // 4. Absolute paths (Windows & POSIX)
  output = output.replace(/\b[A-Za-z]:\\[^\s"'`,;)\]}]+/g, () => {
    counts.absolute_paths += 1
    return REDACTED_MARKER
  })
  output = output.replace(/\b[A-Za-z]:\/[^\s"'`,;)\]}]+/g, () => {
    counts.absolute_paths += 1
    return REDACTED_MARKER
  })
  output = output.replace(
    /(?:\/(?:Users|home|Volumes|var|tmp|opt|etc|mnt|private|Library|Applications|System|srv)(?:\/[^\s"'`,;)\]}]+)+)/g,
    () => {
      counts.absolute_paths += 1
      return REDACTED_MARKER
    },
  )

  // 5. Standalone file names with extensions
  output = output.replace(
    /[\w\u4e00-\u9fa5\-().]+\.(?:dwg|dxf|pdf|docx?|xlsx?|pptx?|ofd|png|jpe?g|tiff?|mp4|mov|txt|md|csv|zip|fwproject|fwbackup|fwspace|fwcanvas|fwtemplate|fwtheme|fwplugin|sqlite|db|key|pem|env|log)\b/gi,
    () => {
      counts.file_names += 1
      return REDACTED_MARKER
    },
  )

  const totalRedactions = Object.values(counts).reduce((sum, value) => sum + value, 0)
  const hasRemainingSensitivePatterns =
    /\b[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}\b/.test(output) ||
    /\b[A-Za-z]:[\\/][^\s]+/.test(output) ||
    /\/(?:Users|home|Volumes)\/[^\s]+/.test(output) ||
    /\b(?:sk-|ghp_|fwk_)[A-Za-z0-9_-]{6,}\b/.test(output)

  return {
    redactedText: output,
    redactionCounts: counts,
    totalRedactions,
    hasRemainingSensitivePatterns,
  }
}

export const SAMPLE_RAW_DIAGNOSTIC_PAYLOAD = [
  'workspace_path=/Users/linwei/Projects/Riverside/总平面图_v3.dwg',
  'windows_mirror=C:\\Users\\linwei\\Documents\\报价清单_2026.xlsx',
  'active_file=消防审查回复表.pdf',
  'contact=linwei.architect@example.com phone=+86 13800138000',
  'local_vault token=fwk_secret_9a8b7c6d5e99',
  'file_body="甲方内部核定单价 1280 元/平米，禁止外发"',
  'engine=pdfium status=ready index_docs=428 wal_mode=enabled',
].join('\n')

export function createDefaultDiagnosticState(): DiagnosticState {
  return {
    autoUpload: false,
    previewBeforeExport: true,
    redactedByDefault: [...DIAGNOSTIC_REDACTED_CATEGORIES],
    sections: [
      {
        section: 'environment',
        status: 'healthy',
        summaryZh: 'macOS / Windows 桌面运行时离线模式就绪，无主动联网句柄',
        summaryEn: 'Desktop runtime ready in strict offline mode with zero active network handles',
        metrics: { osArch: 'arm64 / x64', networkHandles: 0 },
      },
      {
        section: 'preview_engines',
        status: 'healthy',
        summaryZh: 'PDF / OFD / CAD / 媒体预览引擎已隔离沙盒并自检通过',
        summaryEn: 'PDF / OFD / CAD / Media preview engines sandboxed and healthy',
        metrics: { readyEngines: 7, failedEngines: 0 },
      },
      {
        section: 'database',
        status: 'healthy',
        summaryZh: 'SQLite WAL 与 schema 校验一致，完整性检查通过',
        summaryEn: 'SQLite WAL and schema integrity verified',
        metrics: { schemaVersion: 14, integrity: 'ok' },
      },
      {
        section: 'tasks',
        status: 'healthy',
        summaryZh: '后台任务队列空闲，无挂起写锁与残留句柄',
        summaryEn: 'Task queue idle with zero stuck write locks or leaked handles',
        metrics: { activeTasks: 0, failedTasks: 0 },
      },
      {
        section: 'index_health',
        status: 'healthy',
        summaryZh: 'FTS5 本地全文索引与节点元数据保持一致',
        summaryEn: 'Local FTS5 full-text index matches node metadata',
        metrics: { indexedItems: 428, pendingRebuild: 0 },
      },
    ],
  }
}

// ---------- I05: Offline Upgrade ----------

export type OfflineUpgradePackage = {
  packageName: string
  targetVersion: string
  minSupportedCurrentVersion: string
  declaredSha256: string
  computedSha256: string
  hasIrreversibleMigration: boolean
  migrationSummaryZh: string
  migrationSummaryEn: string
  backupPlanReady: boolean
  backupTargetPath: string
  sourceKind: 'local_file' | 'network_url'
}

export type OfflineUpgradeBlocker =
  | 'network_source_forbidden'
  | 'invalid_checksum_format'
  | 'checksum_mismatch'
  | 'invalid_version'
  | 'downgrade_or_same_version'
  | 'current_version_below_minimum'
  | 'backup_plan_required'

export type OfflineUpgradeEvaluation = {
  allowed: boolean
  blockers: OfflineUpgradeBlocker[]
  requiresMigrationConfirmation: boolean
  rollbackAvailable: true
  networkCheck: false
  manualLocalPackageOnly: true
}

const SHA256_HEX_PATTERN = /^[a-fA-F0-9]{64}$/

export function isValidSha256(value: string): boolean {
  return SHA256_HEX_PATTERN.test(value.trim())
}

export function compareSemver(a: string, b: string): number | null {
  const parse = (raw: string): [number, number, number] | null => {
    const match = /^v?(\d+)\.(\d+)\.(\d+)$/.exec(raw.trim())
    if (!match) return null
    return [Number(match[1]), Number(match[2]), Number(match[3])]
  }
  const parsedA = parse(a)
  const parsedB = parse(b)
  if (!parsedA || !parsedB) return null
  for (let i = 0; i < 3; i += 1) {
    const partA = parsedA[i] ?? 0
    const partB = parsedB[i] ?? 0
    if (partA > partB) return 1
    if (partA < partB) return -1
  }
  return 0
}

export function evaluateOfflineUpgrade(
  pkg: OfflineUpgradePackage,
  currentVersion: string,
): OfflineUpgradeEvaluation {
  const blockers: OfflineUpgradeBlocker[] = []

  if (pkg.sourceKind !== 'local_file') {
    blockers.push('network_source_forbidden')
  }

  const declaredValid = isValidSha256(pkg.declaredSha256)
  const computedValid = isValidSha256(pkg.computedSha256)
  if (!declaredValid || !computedValid) {
    blockers.push('invalid_checksum_format')
  } else if (pkg.declaredSha256.trim().toLowerCase() !== pkg.computedSha256.trim().toLowerCase()) {
    blockers.push('checksum_mismatch')
  }

  const targetVsCurrent = compareSemver(pkg.targetVersion, currentVersion)
  const currentVsMin = compareSemver(currentVersion, pkg.minSupportedCurrentVersion)

  if (targetVsCurrent === null || currentVsMin === null) {
    blockers.push('invalid_version')
  } else {
    if (targetVsCurrent <= 0) {
      blockers.push('downgrade_or_same_version')
    }
    if (currentVsMin < 0) {
      blockers.push('current_version_below_minimum')
    }
  }

  if (pkg.hasIrreversibleMigration && (!pkg.backupPlanReady || !pkg.backupTargetPath.trim())) {
    blockers.push('backup_plan_required')
  }

  return {
    allowed: blockers.length === 0,
    blockers,
    requiresMigrationConfirmation: pkg.hasIrreversibleMigration,
    rollbackAvailable: true,
    networkCheck: false,
    manualLocalPackageOnly: true,
  }
}

export const DEFAULT_CURRENT_APP_VERSION = '0.9.0'

export function createDefaultVerifiedUpgradePackage(): OfflineUpgradePackage {
  const validHash = '7f83b1657ff1fc53b92dc18148a1d65dfc2d4b1fa3d677284addd200126d9069'
  return {
    packageName: 'FolderWeave-0.9.1-offline-pkg.tar.gz',
    targetVersion: '0.9.1',
    minSupportedCurrentVersion: '0.8.0',
    declaredSha256: validHash,
    computedSha256: validHash,
    hasIrreversibleMigration: true,
    migrationSummaryZh: '索引表 schema v14 → v15（单向结构升级，不可直接降级回 v0.9.0）',
    migrationSummaryEn: 'Index schema v14 → v15 (one-way migration; cannot downgrade directly to v0.9.0)',
    backupPlanReady: true,
    backupTargetPath: '/Volumes/BackupDisk/FolderWeave-PreUpgrade-0.9.0.fwbackup',
    sourceKind: 'local_file',
  }
}

export function createCorruptedUpgradePackage(): OfflineUpgradePackage {
  return {
    ...createDefaultVerifiedUpgradePackage(),
    packageName: 'FolderWeave-0.9.1-corrupted.tar.gz',
    computedSha256: '000000000000000000000000000000000000000000000000000000000000dead',
  }
}

export function createIncompatibleDowngradePackage(): OfflineUpgradePackage {
  const hash = '2c26b46b68ffc68ff99b453c1d30413413422d706483bfa0f98a5e886266e7ae'
  return {
    ...createDefaultVerifiedUpgradePackage(),
    packageName: 'FolderWeave-0.8.5-downgrade.tar.gz',
    targetVersion: '0.8.5',
    minSupportedCurrentVersion: '0.8.0',
    declaredSha256: hash,
    computedSha256: hash,
    hasIrreversibleMigration: false,
  }
}

// ---------- J03: Reserved Interfaces ----------

export type LocalAiInterfaceState = {
  enabled: boolean
  runtimeInstalled: boolean
  onlineModelCallAllowed: false
  silentModelDownloadAllowed: false
  worksWithoutRuntime: true
}

export type GeographyInterfaceState = {
  saveCoordinatesAllowed: true
  onlineBasemapAllowed: false
  gpsHiddenByDefault: boolean
  sampleLocationLabel: string
  sampleCoordinates: { lat: number; lng: number }
}

export type MobileExchangePayload = {
  exchangeId: string
  relativeAssetRef: string
  projectUuid: string
}

export type MobileCompanionInterfaceState = {
  companionPaired: boolean
  desktopPathInExchangeAllowed: false
  mobileCodeMixedIntoDesktop: false
  worksWithoutCompanion: true
  sampleExchangeRecord: MobileExchangePayload
}

export type ReservedCapabilitiesState = {
  localAi: LocalAiInterfaceState
  geography: GeographyInterfaceState
  mobileCompanion: MobileCompanionInterfaceState
}

export function canEnableLocalAi(state: LocalAiInterfaceState): {
  allowed: boolean
  reason: 'ok' | 'runtime_missing'
} {
  if (!state.runtimeInstalled) {
    return { allowed: false, reason: 'runtime_missing' }
  }
  return { allowed: true, reason: 'ok' }
}

export function validateMobileExchangePayload(payload: MobileExchangePayload): {
  valid: boolean
  reason: 'ok' | 'desktop_path_forbidden' | 'empty_ref'
} {
  const ref = payload.relativeAssetRef.trim()
  if (!ref) {
    return { valid: false, reason: 'empty_ref' }
  }

  const hasAbsoluteOrTraversalPath =
    /^[A-Za-z]:[\\/]/.test(ref) ||
    ref.startsWith('/') ||
    ref.startsWith('\\\\') ||
    /^file:\/\//i.test(ref) ||
    ref.includes('..')

  if (hasAbsoluteOrTraversalPath) {
    return { valid: false, reason: 'desktop_path_forbidden' }
  }

  return { valid: true, reason: 'ok' }
}

export function createDefaultReservedCapabilitiesState(): ReservedCapabilitiesState {
  return {
    localAi: {
      enabled: false,
      runtimeInstalled: false,
      onlineModelCallAllowed: false,
      silentModelDownloadAllowed: false,
      worksWithoutRuntime: true,
    },
    geography: {
      saveCoordinatesAllowed: true,
      onlineBasemapAllowed: false,
      gpsHiddenByDefault: true,
      sampleLocationLabel: '滨河改造一期 · 勘察点 A03',
      sampleCoordinates: { lat: 31.2304, lng: 121.4737 },
    },
    mobileCompanion: {
      companionPaired: false,
      desktopPathInExchangeAllowed: false,
      mobileCodeMixedIntoDesktop: false,
      worksWithoutCompanion: true,
      sampleExchangeRecord: {
        exchangeId: 'ex-mob-20261220-01',
        relativeAssetRef: 'assets/field-notes/site-a03.jpg',
        projectUuid: 'proj-9b1deb4d-3b7d-4bad-9bdd-2b0d7b3dcb6d',
      },
    },
  }
}
