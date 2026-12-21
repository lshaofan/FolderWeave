import type {
  ContextMenuAction,
  ContextMenuPermissionState,
  ContextMenuPlatform,
  DensityMode,
  DiagnosticRedactedCategory,
  DiagnosticSection,
  GlobalShortcutAction,
  OfflineUpgradeBlocker,
  ThemeId,
  ThemePackageViolation,
} from './bridge/platform'

export type PlatformLanguage = 'zh' | 'en'

export type PlatformWords = {
  title: string
  tablistLabel: string
  languageToggle: string
  offlineRedLineBadge: string
  tabs: {
    themes: string
    shortcuts: string
    diagnostics: string
    upgrade: string
    reserved: string
  }
  themesSection: {
    title: string
    themeGroupLabel: string
    themes: Record<ThemeId, string>
    followSystemLabel: string
    densityGroupLabel: string
    densities: Record<DensityMode, string>
    highContrastLabel: string
    reducedMotionLabel: string
    validatorTitle: string
    forbidScriptsBadge: string
    packageNameLabel: string
    packageJsonLabel: string
    loadValidPreset: string
    loadMaliciousPreset: string
    validateAction: string
    applyThemeAction: string
    validResultNotice: (name: string, tokenCount: string) => string
    appliedFeedback: (name: string) => string
    rejectedResultAlert: (patterns: string) => string
    violations: Record<ThemePackageViolation, string>
  }
  shortcutsSection: {
    shortcutsTitle: string
    masterToggleLabel: string
    defaultOffBadge: string
    enabledBadge: string
    noKeyloggingBadge: string
    releaseOnDisableBadge: string
    actions: Record<GlobalShortcutAction, string>
    comboInputLabel: (actionName: string) => string
    registeredBadge: string
    releasedBadge: string
    conflictBadge: string
    duplicateConflictAlert: (combo: string, otherAction: string) => string
    osReservedConflictAlert: (combo: string) => string
    recoverFallbackAction: string
    contextMenuTitle: string
    contextMenuToggleLabel: string
    reuseInstanceBadge: string
    zeroResidueBadge: string
    noBypassDeniedBadge: string
    platforms: Record<ContextMenuPlatform, string>
    contextActionsTitle: string
    contextActions: Record<ContextMenuAction, string>
    permissionLabel: string
    permissions: Record<ContextMenuPermissionState, string>
    platformRegisteredBadge: (count: string) => string
    platformInactiveZeroResidueBadge: string
    permissionDeniedAlert: string
  }
  diagnosticsSection: {
    title: string
    zeroAutoUploadBadge: string
    previewBeforeExportBadge: string
    redactedByDefaultTitle: string
    redactedCategories: Record<DiagnosticRedactedCategory, string>
    sectionsTitle: string
    sections: Record<DiagnosticSection, string>
    healthyBadge: string
    degradedBadge: string
    redactionPreviewTitle: string
    rawInputLabel: string
    scrubbedOutputLabel: string
    redactedCountBadge: (count: string) => string
    exportAction: string
    exportSuccess: (count: string) => string
  }
  upgradeSection: {
    title: string
    zeroNetworkCheckBadge: string
    localManualOnlyBadge: string
    rollbackReadyBadge: string
    currentVersionBadge: (version: string) => string
    loadVerifiedPreset: string
    loadCorruptedPreset: string
    loadDowngradePreset: string
    packageNameLabel: string
    targetVersionLabel: string
    declaredShaLabel: string
    computedShaLabel: string
    backupTargetLabel: string
    backupReadyLabel: string
    migrationWarningTitle: string
    migrationAcknowledgeLabel: string
    evaluationPassedBadge: string
    evaluationBlockedAlert: string
    blockers: Record<OfflineUpgradeBlocker, string>
    confirmUpgradeAction: string
    upgradeScheduledFeedback: (version: string, backupPath: string) => string
  }
  reservedSection: {
    localAiTitle: string
    localAiDefaultOffBadge: string
    localAiNoOnlineBadge: string
    localAiNoSilentDownloadBadge: string
    localAiWorksWithoutRuntimeBadge: string
    localAiEnableLabel: string
    localAiRuntimeLabel: string
    localAiRuntimeMissingAlert: string
    geographyTitle: string
    geoLocalCoordsAllowedBadge: string
    geoNoOnlineBasemapBadge: string
    geoHiddenByDefaultBadge: string
    geoRevealToggleLabel: string
    geoHiddenValue: string
    geoLocationLabel: string
    mobileTitle: string
    mobileNoDesktopPathBadge: string
    mobileCodeIsolatedBadge: string
    mobileWorksWithoutCompanionBadge: string
    mobileExchangeRefLabel: string
    mobileExchangeValidBadge: string
    mobileDesktopPathAlert: string
    mobileEmptyRefAlert: string
  }
}

export const platformCopy: Record<PlatformLanguage, PlatformWords> = {
  zh: {
    title: '平台偏好、诊断与发布就绪中心',
    tablistLabel: '平台偏好与发布就绪分区',
    languageToggle: 'EN',
    offlineRedLineBadge: '严格离线 · 零联网 · 零遥测',
    tabs: {
      themes: '外观与主题包',
      shortcuts: '全局快捷键与系统菜单',
      diagnostics: '诊断脱敏预览',
      upgrade: '离线升级包',
      reserved: '预留能力边界',
    },
    themesSection: {
      title: '外观、密度与可访问性（I03）',
      themeGroupLabel: '主题切换（4 套内置语义主题）',
      themes: {
        su_bai: '素白',
        mo_ye: '墨夜',
        zhi_mo: '纸墨',
        song_qing: '松青',
      },
      followSystemLabel: '跟随系统浅色 / 深色模式（默认开启）',
      densityGroupLabel: '界面密度（3 档）',
      densities: {
        compact: '紧凑（32px 行高）',
        comfortable: '标准（36px 行高）',
        relaxed: '宽松（44px 行高）',
      },
      highContrastLabel: '高对比度轮廓与系统色增强',
      reducedMotionLabel: '减少动态效果（立即切换）',
      validatorTitle: '.fwtheme 声明式主题包校验器',
      forbidScriptsBadge: '纯变量 · 禁止脚本与外链',
      packageNameLabel: '主题包文件名（须以 .fwtheme 结尾）',
      packageJsonLabel: '主题包 JSON 内容',
      loadValidPreset: '载入合法示例',
      loadMaliciousPreset: '模拟脚本/外链注入',
      validateAction: '校验主题包',
      applyThemeAction: '应用已校验主题包',
      validResultNotice: (name, tokenCount) =>
        `校验通过：主题「${name}」包含 ${tokenCount} 个纯 CSS 语义变量，无脚本与外部链接。`,
      appliedFeedback: (name) => `已安全加载声明式主题包「${name}」。`,
      rejectedResultAlert: (patterns) =>
        `已拒绝不安全主题包：检测到违规项（${patterns}），未执行任何加载。`,
      violations: {
        invalid_extension: '文件后缀必须为 .fwtheme',
        invalid_json: '主题包不是合法 JSON 格式',
        invalid_format: '主题包缺少 format: "folderweave.theme" 声明',
        unsupported_schema_version: '主题包 schemaVersion 须为 1',
        missing_tokens: '缺少有效的 tokens 声明对象',
        invalid_token_key: '仅允许 -- 前缀的 CSS 语义变量键名与字符串值',
        invalid_token_value: '变量值仅允许安全声明式 CSS 文本',
        forbidden_script: '禁止包含 <script> 标签',
        forbidden_html_tag: '禁止包含 HTML/SVG 标签',
        forbidden_javascript_uri: '禁止包含 javascript: 伪协议',
        forbidden_data_uri: '禁止包含 data: URI',
        forbidden_external_url: '禁止包含 http:// 或 https:// 外部链接',
        forbidden_protocol_relative_url: '禁止包含协议相对外链（//）',
        forbidden_css_url: '禁止包含 url(...) 资源引用',
        forbidden_css_import: '禁止包含 @import 外部样式导入',
        forbidden_css_expression: '禁止包含 expression(...) 表达式',
      },
    },
    shortcutsSection: {
      shortcutsTitle: '全局快捷键（I01）',
      masterToggleLabel: '启用系统级全局快捷键（默认关闭）',
      defaultOffBadge: '默认关闭',
      enabledBadge: '已启用',
      noKeyloggingBadge: '绝不记录无关按键',
      releaseOnDisableBadge: '关闭即释放全部系统热键',
      actions: {
        summon_window: '呼出织档主窗口',
        quick_search: '全局快速检索',
        quick_todo: '快速新建待办',
        quick_note: '快速记录便笺',
        inbox: '打开收集箱',
      },
      comboInputLabel: (actionName) => `${actionName} 组合键`,
      registeredBadge: '已注册',
      releasedBadge: '已释放',
      conflictBadge: '键位冲突',
      duplicateConflictAlert: (combo, otherAction) =>
        `组合键 ${combo} 与「${otherAction}」冲突，请修改或恢复默认键位。`,
      osReservedConflictAlert: (combo) =>
        `组合键 ${combo} 为操作系统保留热键，禁止抢占，请更换或恢复默认键位。`,
      recoverFallbackAction: '恢复默认键位',
      contextMenuTitle: '系统右键菜单集成（I02）',
      contextMenuToggleLabel: '启用系统文件管理器右键菜单（默认关闭）',
      reuseInstanceBadge: '触发时复用已有窗口实例',
      zeroResidueBadge: '关闭或卸载零注册表/扩展残留',
      noBypassDeniedBadge: '严禁绕过系统拒权',
      platforms: {
        windows_explorer: 'Windows 资源管理器',
        macos_finder: 'macOS 访达（Finder）',
      },
      contextActionsTitle: '注册的 3 项本地动作',
      contextActions: {
        open: '在织档中打开',
        preview: '快速预览',
        collect_to_inbox: '收集到收集箱',
      },
      permissionLabel: '系统集成权限状态',
      permissions: {
        not_requested: '尚未授权',
        granted: '用户已授权',
        denied: '系统/用户已拒绝',
      },
      platformRegisteredBadge: (count) => `已注册 ${count} 项动作`,
      platformInactiveZeroResidueBadge: '未注册 · 零残留',
      permissionDeniedAlert: '系统或用户已拒绝集成权限：已停止注册且绝不尝试绕过权限边界。',
    },
    diagnosticsSection: {
      title: '本地诊断报告与默认脱敏预览（I04）',
      zeroAutoUploadBadge: '禁止自动上传（autoUpload: false）',
      previewBeforeExportBadge: '导出前必须完整预览',
      redactedByDefaultTitle: '默认脱敏覆盖 5 类敏感信息',
      redactedCategories: {
        file_names: '文件名',
        absolute_paths: '绝对路径',
        file_body: '文件正文片段',
        personal_info: '个人邮箱与电话',
        credentials: '口令与凭据令牌',
      },
      sectionsTitle: '5 项本地健康检查分区',
      sections: {
        environment: '运行环境',
        preview_engines: '预览引擎',
        database: '本地数据库',
        tasks: '后台任务队列',
        index_health: '索引健康度',
      },
      healthyBadge: '正常',
      degradedBadge: '需关注',
      redactionPreviewTitle: '交互式脱敏预览与本地导出',
      rawInputLabel: '原始诊断采样输入（含敏感信息，仅内存脱敏）',
      scrubbedOutputLabel: '脱敏后待导出内容预览',
      redactedCountBadge: (count) => `已脱敏 ${count} 处敏感片段`,
      exportAction: '确认脱敏预览并导出本地诊断包',
      exportSuccess: (count) => `已本地导出脱敏诊断报告（共替换 ${count} 处敏感信息，未执行联网上传）。`,
    },
    upgradeSection: {
      title: '离线本地升级包导入器（I05）',
      zeroNetworkCheckBadge: '禁止联网检查更新（networkCheck: false）',
      localManualOnlyBadge: '仅支持手动导入本地包',
      rollbackReadyBadge: '失败自动回滚保护',
      currentVersionBadge: (version) => `当前版本 v${version}`,
      loadVerifiedPreset: '载入校验通过的 0.9.1 包',
      loadCorruptedPreset: '模拟损坏校验和包',
      loadDowngradePreset: '模拟不兼容降级包',
      packageNameLabel: '本地升级包文件',
      targetVersionLabel: '目标版本号',
      declaredShaLabel: '清单声明 SHA-256',
      computedShaLabel: '本地计算 SHA-256',
      backupTargetLabel: '升级前自动备份路径',
      backupReadyLabel: '升级前备份计划已就绪',
      migrationWarningTitle: '不可逆结构迁移提醒',
      migrationAcknowledgeLabel: '我已阅读不可逆迁移说明并确认升级前备份路径可用',
      evaluationPassedBadge: '校验通过 · 可执行离线升级',
      evaluationBlockedAlert: '升级包未通过安全校验，已中止升级流程。',
      blockers: {
        network_source_forbidden: '禁止从网络链接拉取升级包，仅接受本地文件',
        invalid_checksum_format: 'SHA-256 校验和格式非法（须为 64 位十六进制）',
        checksum_mismatch: 'SHA-256 校验和不匹配：升级包可能已损坏或被篡改',
        invalid_version: '版本号格式无法解析',
        downgrade_or_same_version: '禁止降级或重复安装同版本包',
        current_version_below_minimum: '当前版本低于升级包要求的最低基线版本',
        backup_plan_required: '存在不可逆迁移时必须先确认升级前备份计划',
      },
      confirmUpgradeAction: '确认执行离线本地升级',
      upgradeScheduledFeedback: (version, backupPath) =>
        `已就绪离线升级至 v${version}：升级前将备份至 ${backupPath}，若失败自动回滚。`,
    },
    reservedSection: {
      localAiTitle: '本地 AI 预留接口（J03 · Local AI）',
      localAiDefaultOffBadge: '默认关闭',
      localAiNoOnlineBadge: '禁止在线模型调用',
      localAiNoSilentDownloadBadge: '禁止静默下载模型',
      localAiWorksWithoutRuntimeBadge: '无本地运行时仍正常工作',
      localAiEnableLabel: '启用本地 AI 能力插槽',
      localAiRuntimeLabel: '已检测到用户手动安装的本地运行时',
      localAiRuntimeMissingAlert: '未检测到本地运行时：绝不静默下载或回退到在线模型，织档核心功能不受影响。',
      geographyTitle: '地理信息预留接口（J03 · Geography）',
      geoLocalCoordsAllowedBadge: '允许本地保存坐标元数据',
      geoNoOnlineBasemapBadge: '禁止加载在线地图底图',
      geoHiddenByDefaultBadge: 'GPS 坐标默认隐藏',
      geoRevealToggleLabel: '临时显示本条记录 GPS 坐标',
      geoHiddenValue: '已默认隐藏（仅本地存储，不请求在线底图）',
      geoLocationLabel: '本地点位记录',
      mobileTitle: '移动端伴侣预留接口（J03 · Mobile Companion）',
      mobileNoDesktopPathBadge: '交换协议禁止携带桌面绝对路径',
      mobileCodeIsolatedBadge: '移动端代码不混入桌面端',
      mobileWorksWithoutCompanionBadge: '无移动端伴侣仍正常工作',
      mobileExchangeRefLabel: '交换包相对资源标识（relativeAssetRef）',
      mobileExchangeValidBadge: '仅含相对标识 · 符合离线交换边界',
      mobileDesktopPathAlert: '已拦截：交换载荷包含桌面绝对路径或上级穿越，违反移动端边界约束。',
      mobileEmptyRefAlert: '请输入有效的相对资源标识。',
    },
  },
  en: {
    title: 'Platform Preferences, Diagnostics & Release Readiness',
    tablistLabel: 'Platform preferences and release sections',
    languageToggle: '中文',
    offlineRedLineBadge: 'Strict Offline · Zero Networking · Zero Telemetry',
    tabs: {
      themes: 'Themes & .fwtheme',
      shortcuts: 'Shortcuts & Context Menu',
      diagnostics: 'Redacted Diagnostics',
      upgrade: 'Offline Upgrade',
      reserved: 'Reserved Interfaces',
    },
    themesSection: {
      title: 'Themes, Density & Accessibility (I03)',
      themeGroupLabel: 'Built-in semantic themes (4)',
      themes: {
        su_bai: 'Su Bai (Light)',
        mo_ye: 'Mo Ye (Dark)',
        zhi_mo: 'Zhi Mo (Paper)',
        song_qing: 'Song Qing (Pine)',
      },
      followSystemLabel: 'Follow system light / dark appearance (ON by default)',
      densityGroupLabel: 'Interface density (3 levels)',
      densities: {
        compact: 'Compact (32px rows)',
        comfortable: 'Comfortable (36px rows)',
        relaxed: 'Relaxed (44px rows)',
      },
      highContrastLabel: 'High-contrast outlines and system color cues',
      reducedMotionLabel: 'Reduced motion (instant state switches)',
      validatorTitle: '.fwtheme Declarative Theme Package Validator',
      forbidScriptsBadge: 'Tokens only · No scripts or external URLs',
      packageNameLabel: 'Theme package filename (must end with .fwtheme)',
      packageJsonLabel: 'Theme package JSON content',
      loadValidPreset: 'Load valid sample',
      loadMaliciousPreset: 'Simulate script / URL injection',
      validateAction: 'Validate theme package',
      applyThemeAction: 'Apply validated theme',
      validResultNotice: (name, tokenCount) =>
        `Validation passed: theme "${name}" declares ${tokenCount} safe CSS semantic tokens with zero scripts or external URLs.`,
      appliedFeedback: (name) => `Loaded declarative theme package "${name}".`,
      rejectedResultAlert: (patterns) =>
        `Unsafe theme package rejected: detected forbidden pattern(s) (${patterns}). Nothing was loaded.`,
      violations: {
        invalid_extension: 'Filename must use the .fwtheme extension',
        invalid_json: 'Package payload is not valid JSON',
        invalid_format: 'Theme package must declare format: "folderweave.theme"',
        unsupported_schema_version: 'Theme package schemaVersion must be 1',
        missing_tokens: 'Missing declarative tokens object',
        invalid_token_key: 'Only -- prefixed CSS token keys with string values are permitted',
        invalid_token_value: 'Token value must be a safe declarative CSS string',
        forbidden_script: 'Contains forbidden <script> tag',
        forbidden_html_tag: 'Contains forbidden HTML/SVG tag',
        forbidden_javascript_uri: 'Contains forbidden javascript: URI',
        forbidden_data_uri: 'Contains forbidden data: URI',
        forbidden_external_url: 'Contains forbidden http:// or https:// external URL',
        forbidden_protocol_relative_url: 'Contains forbidden protocol-relative external URL (//)',
        forbidden_css_url: 'Contains forbidden url(...) CSS function',
        forbidden_css_import: 'Contains forbidden @import directive',
        forbidden_css_expression: 'Contains forbidden expression(...) CSS call',
      },
    },
    shortcutsSection: {
      shortcutsTitle: 'Global Shortcuts (I01)',
      masterToggleLabel: 'Enable system-wide global shortcuts (OFF by default)',
      defaultOffBadge: 'OFF by default',
      enabledBadge: 'Enabled',
      noKeyloggingBadge: 'Never logs unrelated keys',
      releaseOnDisableBadge: 'Releases all bindings on disable',
      actions: {
        summon_window: 'Summon main window',
        quick_search: 'Quick search',
        quick_todo: 'Quick todo',
        quick_note: 'Quick note',
        inbox: 'Open inbox',
      },
      comboInputLabel: (actionName) => `${actionName} shortcut`,
      registeredBadge: 'Registered',
      releasedBadge: 'Released',
      conflictBadge: 'Conflict',
      duplicateConflictAlert: (combo, otherAction) =>
        `Shortcut ${combo} conflicts with "${otherAction}". Change it or restore default.`,
      osReservedConflictAlert: (combo) =>
        `Shortcut ${combo} is reserved by the OS and cannot be hijacked. Restore default.`,
      recoverFallbackAction: 'Restore default',
      contextMenuTitle: 'System Context Menu Integration (I02)',
      contextMenuToggleLabel: 'Enable OS file manager context menu (OFF by default)',
      reuseInstanceBadge: 'Reuses running window instance',
      zeroResidueBadge: 'Zero residue on disable or uninstall',
      noBypassDeniedBadge: 'Never bypasses denied permission',
      platforms: {
        windows_explorer: 'Windows Explorer',
        macos_finder: 'macOS Finder',
      },
      contextActionsTitle: '3 local actions registered when authorized',
      contextActions: {
        open: 'Open in FolderWeave',
        preview: 'Quick preview',
        collect_to_inbox: 'Collect to Inbox',
      },
      permissionLabel: 'OS integration permission',
      permissions: {
        not_requested: 'Not requested',
        granted: 'Granted by user',
        denied: 'Denied by OS / user',
      },
      platformRegisteredBadge: (count) => `${count} actions registered`,
      platformInactiveZeroResidueBadge: 'Inactive · zero residue',
      permissionDeniedAlert:
        'Permission denied by OS/user: registration is blocked and FolderWeave never attempts a bypass.',
    },
    diagnosticsSection: {
      title: 'Local Diagnostics & Default Redaction Preview (I04)',
      zeroAutoUploadBadge: 'Zero auto-upload (autoUpload: false)',
      previewBeforeExportBadge: 'Preview required before export',
      redactedByDefaultTitle: '5 sensitive categories redacted by default',
      redactedCategories: {
        file_names: 'File names',
        absolute_paths: 'Absolute paths',
        file_body: 'File body snippets',
        personal_info: 'Personal emails & phones',
        credentials: 'Credentials & tokens',
      },
      sectionsTitle: '5 local health check sections',
      sections: {
        environment: 'Environment',
        preview_engines: 'Preview engines',
        database: 'Database',
        tasks: 'Tasks',
        index_health: 'Index health',
      },
      healthyBadge: 'Healthy',
      degradedBadge: 'Degraded',
      redactionPreviewTitle: 'Interactive Redaction Preview & Local Export',
      rawInputLabel: 'Raw diagnostic sample input (scrubbed locally in memory)',
      scrubbedOutputLabel: 'Redacted payload preview before export',
      redactedCountBadge: (count) => `${count} sensitive spans redacted`,
      exportAction: 'Confirm preview & export local report',
      exportSuccess: (count) =>
        `Exported redacted diagnostic report locally (${count} sensitive spans scrubbed; zero network upload).`,
    },
    upgradeSection: {
      title: 'Offline Local Upgrade Importer (I05)',
      zeroNetworkCheckBadge: 'Zero network update check (networkCheck: false)',
      localManualOnlyBadge: 'Manual local package only',
      rollbackReadyBadge: 'Automatic rollback on failure',
      currentVersionBadge: (version) => `Current v${version}`,
      loadVerifiedPreset: 'Load verified 0.9.1 package',
      loadCorruptedPreset: 'Simulate corrupted checksum',
      loadDowngradePreset: 'Simulate incompatible downgrade',
      packageNameLabel: 'Local package file',
      targetVersionLabel: 'Target version',
      declaredShaLabel: 'Manifest SHA-256',
      computedShaLabel: 'Computed SHA-256',
      backupTargetLabel: 'Pre-upgrade backup destination',
      backupReadyLabel: 'Pre-upgrade backup plan is ready',
      migrationWarningTitle: 'Irreversible schema migration warning',
      migrationAcknowledgeLabel:
        'I understand this migration is irreversible and confirm the pre-upgrade backup plan',
      evaluationPassedBadge: 'Verified · ready for offline upgrade',
      evaluationBlockedAlert: 'Upgrade package failed safety verification and has been blocked.',
      blockers: {
        network_source_forbidden: 'Network update URLs are forbidden; select a local package file',
        invalid_checksum_format: 'Invalid SHA-256 format (must be 64 hex characters)',
        checksum_mismatch: 'SHA-256 mismatch: package may be corrupted or tampered with',
        invalid_version: 'Invalid semantic version format',
        downgrade_or_same_version: 'Downgrade or same-version package is blocked',
        current_version_below_minimum: 'Current version is below package minimum baseline',
        backup_plan_required: 'A pre-upgrade backup plan is required for irreversible migrations',
      },
      confirmUpgradeAction: 'Confirm local offline upgrade',
      upgradeScheduledFeedback: (version, backupPath) =>
        `Offline upgrade to v${version} ready: pre-upgrade backup at ${backupPath} with rollback on failure.`,
    },
    reservedSection: {
      localAiTitle: 'Local AI Reserved Interface (J03)',
      localAiDefaultOffBadge: 'OFF by default',
      localAiNoOnlineBadge: 'Online model calls forbidden',
      localAiNoSilentDownloadBadge: 'Silent model download forbidden',
      localAiWorksWithoutRuntimeBadge: 'Works without local runtime',
      localAiEnableLabel: 'Enable local AI slot',
      localAiRuntimeLabel: 'User-installed local runtime detected',
      localAiRuntimeMissingAlert:
        'No local runtime installed: FolderWeave never silently downloads models or calls online APIs, and continues working normally.',
      geographyTitle: 'Geography Reserved Interface (J03)',
      geoLocalCoordsAllowedBadge: 'Local coordinates storage allowed',
      geoNoOnlineBasemapBadge: 'Online basemap forbidden',
      geoHiddenByDefaultBadge: 'GPS hidden by default',
      geoRevealToggleLabel: 'Temporarily reveal GPS coordinates for this record',
      geoHiddenValue: 'Hidden by default (stored locally only, no online basemap)',
      geoLocationLabel: 'Local coordinate record',
      mobileTitle: 'Mobile Companion Reserved Interface (J03)',
      mobileNoDesktopPathBadge: 'Desktop paths forbidden in exchange',
      mobileCodeIsolatedBadge: 'Mobile code never mixed into desktop',
      mobileWorksWithoutCompanionBadge: 'Works without companion app',
      mobileExchangeRefLabel: 'Exchange relative asset reference (relativeAssetRef)',
      mobileExchangeValidBadge: 'Relative reference only · compliant exchange payload',
      mobileDesktopPathAlert:
        'Blocked: exchange payload contains a desktop absolute path or traversal sequence.',
      mobileEmptyRefAlert: 'Please enter a valid relative asset reference.',
    },
  },
}
