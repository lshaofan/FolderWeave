import type {
  AutoLockTrigger,
  DeliveryOutputMode,
  DerivedSurface,
  ExclusiveFormatExtension,
  ReportFormat,
  ReportPeriod,
  VerifiedCrossModule,
} from './bridge/delivery'

export type DeliveryLanguage = 'zh' | 'en'

export type DeliveryWords = {
  title: string
  tablistLabel: string
  languageToggle: string
  lockedBanner: string
  frozenBanner: string
  portableDisconnectedBanner: string
  tabs: {
    crypto: string
    backup: string
    exchange: string
    freeze: string
    formats: string
  }
  cryptoSection: {
    title: string
    encryptionLabel: string
    appLockLabel: string
    defaultOffBadge: string
    enabledBadge: string
    noOnlineRecoveryNotice: string
    noOriginalModificationNotice: string
    triggersTitle: string
    triggers: Record<AutoLockTrigger, string>
    lockStatusTitle: string
    lockedStateBadge: string
    unlockedStateBadge: string
    staleBlockedBadge: string
    reauthRequiredBadge: string
    lockNowAction: string
    passphraseLabel: string
    passphrasePlaceholder: string
    unlockAction: string
    wrongKeyAlert: (attempts: string) => string
    unlockSuccess: string
    lockSuccess: string
    derivedSurfacesTitle: string
    derivedSurfaceLocked: string
    derivedSurfaceActive: string
    derivedSurfaces: Record<DerivedSurface, string>
  }
  backupSection: {
    title: string
    autoBackupLabel: string
    autoBackupDefaultOffBadge: string
    autoBackupOnBadge: string
    dailyKeepLabel: string
    weeklyKeepLabel: string
    projectRootLabel: string
    targetPathLabel: string
    targetPathPlaceholder: string
    encryptedBackupBadge: string
    plainBackupBadge: string
    encryptedPolicyNotice: string
    pathValidBadge: string
    pathInsideProjectAlert: string
    pathEmptyAlert: string
    runBackupAction: string
    verifyAction: string
    backupCreatedFeedback: (id: string) => string
    recordsTitle: string
    hashLabel: string
    verifiedBadge: string
    unverifiedBadge: string
    outsideProjectBadge: string
  }
  exchangeSection: {
    exchangeTitle: string
    packageKindLabel: string
    kindFull: string
    kindIncremental: string
    packageIdLabel: string
    baselineIdLabel: string
    baselineRequiredAlert: string
    recoveryCopyLabel: string
    sourceChangedLabel: string
    deliveryDiffLabel: string
    diffAdded: (count: string) => string
    diffModified: (count: string) => string
    diffDeleted: (count: string) => string
    conflictsTitle: (count: string) => string
    conflictStrategyBadge: string
    conflictLocalLabel: string
    conflictIncomingLabel: string
    importAction: string
    importBlockedAlert: string
    importSuccess: (pkgId: string) => string
    importIdempotentBadge: string
    deliveryTitle: string
    recipientLabel: string
    recipientPlaceholder: string
    outputModeLabel: string
    outputModes: Record<DeliveryOutputMode, string>
    autoSendDisabledBadge: string
    privateBlockedLabel: string
    revokedBlockedLabel: string
    missingBytesLabel: string
    missingFinalsCount: (count: string) => string
    duplicatesCount: (count: string) => string
    preflightPassBadge: string
    preflightBlockedAlert: string
    missingBytesWarning: string
    runDeliveryAction: string
    deliverySuccess: (recipient: string, mode: string) => string
    reportTitle: string
    periodLabel: string
    periods: Record<ReportPeriod, string>
    customFromLabel: string
    customToLabel: string
    formatLabel: string
    formats: Record<ReportFormat, string>
    generateReportAction: string
    reportSuccess: (format: string, period: string) => string
  }
  freezeSection: {
    freezeTitle: string
    frozenBadge: string
    writableBadge: string
    freezeAction: string
    unfreezeAction: string
    freezePolicyNotice: string
    osPermissionsPreservedBadge: string
    archiveRestorableBadge: string
    openBlockersTitle: (count: string) => string
    openBlockersEmpty: string
    externalDepsTitle: (count: string) => string
    runArchiveCheckAction: string
    archiveCheckSuccess: string
    portableTitle: string
    portableEnabledLabel: string
    driveConnectedLabel: string
    driveLabelText: (label: string) => string
    portableConnectedBadge: string
    portableDisconnectedBadge: string
    portableStoppedAlert: string
    noCredentialCopyNotice: string
    macReauthNotice: string
  }
  formatsSection: {
    formatsTitle: string
    noGenericHijackNotice: string
    versionLabel: (current: string, max: string) => string
    compatibleBadge: string
    unknownFutureReadOnlyBadge: string
    corruptedRejectedBadge: string
    toggleCorruptedAction: string
    restoreFormatAction: string
    formatDescriptions: Record<ExclusiveFormatExtension, string>
    crossModuleTitle: string
    spaceFilterLabel: string
    moduleFilterLabel: string
    moduleAll: string
    searchLabel: string
    searchPlaceholder: string
    nodeKindCountBadge: (count: string) => string
    parityMatchedBadge: (count: string) => string
    parityMismatchBadge: string
    hiddenIsolationNotice: (otherSpace: string, redacted: string) => string
    lockedCrossModuleNotice: string
    emptyResults: string
    sourceRecordLabel: (id: string) => string
    modules: Record<VerifiedCrossModule, string>
  }
}

export const deliveryCopy: Record<DeliveryLanguage, DeliveryWords> = {
  zh: {
    title: '交付、加密与离线归档中心',
    tablistLabel: '交付与加密分区',
    languageToggle: 'EN',
    lockedBanner: '工作区已锁定：6 类派生数据面已隔离，过期响应已阻断，解锁需重新验证口令。',
    frozenBanner: '项目已冻结：织档内写入操作已阻止，操作系统原文件权限保持不变。',
    portableDisconnectedBanner: '便携介质已断开：已立即停止全部写入操作，重连后需核验状态。',
    tabs: {
      crypto: '加密与锁定',
      backup: '备份与恢复',
      exchange: '离线交换与交付',
      freeze: '冻结、归档与便携',
      formats: '专属格式与跨模块汇总',
    },
    cryptoSection: {
      title: '本地加密与应用锁（H02 / H03）',
      encryptionLabel: '启用项目本地加密（默认关闭）',
      appLockLabel: '启用应用锁（默认关闭）',
      defaultOffBadge: '默认关闭',
      enabledBadge: '已启用',
      noOnlineRecoveryNotice: '不支持在线找回密钥：遗失口令无法通过云端或厂商恢复，请离线妥善保管。',
      noOriginalModificationNotice: '本地加密仅作用于织档管理库与派生面，绝不修改或重加密用户原件。',
      triggersTitle: '自动锁定触发条件',
      triggers: {
        manual: '手动立即锁定',
        idle: '空闲超时自动锁定',
        screen_lock: '系统锁屏时自动锁定',
      },
      lockStatusTitle: '锁定状态与派生数据面隔离',
      lockedStateBadge: '已锁定',
      unlockedStateBadge: '已解锁',
      staleBlockedBadge: '过期异步响应已阻断',
      reauthRequiredBadge: '解锁须重新认证',
      lockNowAction: '立即锁定工作区',
      passphraseLabel: '解锁口令',
      passphrasePlaceholder: '输入本地口令（演示口令：weave-key）',
      unlockAction: '验证口令并解锁',
      wrongKeyAlert: (attempts) =>
        `口令校验失败（已拦截 ${attempts} 次）：已拒绝访问且未泄露任何派生缓存或元数据。`,
      unlockSuccess: '口令校验通过，已重新认证并解锁工作区。',
      lockSuccess: '工作区已锁定，6 类派生数据面已全部隔离并阻断过期响应。',
      derivedSurfacesTitle: '锁定覆盖的 6 类派生数据面',
      derivedSurfaceLocked: '已隔离锁定',
      derivedSurfaceActive: '已解锁可用',
      derivedSurfaces: {
        attachments: '托管附件',
        snapshots: '历史快照',
        fulltext_index: '全文索引',
        preview_cache: '预览缓存',
        temp_outputs: '临时输出',
        task_handles: '后台任务句柄',
      },
    },
    backupSection: {
      title: '本地备份与校验恢复（H04）',
      autoBackupLabel: '启用定时自动备份（默认关闭）',
      autoBackupDefaultOffBadge: '自动备份默认关闭',
      autoBackupOnBadge: '自动备份已启用',
      dailyKeepLabel: '每日保留份数',
      weeklyKeepLabel: '每周保留份数',
      projectRootLabel: '当前项目根目录',
      targetPathLabel: '备份目标路径（须位于项目目录外）',
      targetPathPlaceholder: '例如：/Volumes/BackupDisk/FolderWeaveBackups',
      encryptedBackupBadge: '加密项目保持加密备份',
      plainBackupBadge: '常规 SHA-256 校验备份',
      encryptedPolicyNotice: '加密项目的备份包始终保持加密形态，不降级为明文输出。',
      pathValidBadge: '目标位于项目目录外',
      pathInsideProjectAlert: '禁止将备份写入项目目录内部，请改选独立磁盘或项目外路径。',
      pathEmptyAlert: '请填写有效的备份目标路径。',
      runBackupAction: '立即生成校验备份',
      verifyAction: '复核 SHA-256 校验值',
      backupCreatedFeedback: (id) => `已生成并校验本地备份 ${id}（SHA-256 一致）。`,
      recordsTitle: '备份记录与 SHA-256 核验',
      hashLabel: 'SHA-256',
      verifiedBadge: '校验通过',
      unverifiedBadge: '待复核',
      outsideProjectBadge: '项目外存储',
    },
    exchangeSection: {
      exchangeTitle: '离线交换与增量包导入（H05 / H06）',
      packageKindLabel: '交换包模式',
      kindFull: '全量离线包（.fwproject）',
      kindIncremental: '增量离线包（需共同基线）',
      packageIdLabel: '包标识（幂等键）',
      baselineIdLabel: '共同基线 ID',
      baselineRequiredAlert: '增量包必须指定共同基线 ID，不可用交付差异包替代增量包。',
      recoveryCopyLabel: '导入前已生成可回退恢复副本',
      sourceChangedLabel: '模拟打包期间源文件发生变更（触发中止）',
      deliveryDiffLabel: '标记为仅交付差异（禁止替代增量包）',
      diffAdded: (count) => `新增 ${count}`,
      diffModified: (count) => `修改 ${count}`,
      diffDeleted: (count) => `删除 ${count}`,
      conflictsTitle: (count) => `冲突项预览（${count} 项）`,
      conflictStrategyBadge: '保留双方 · 永不静默覆盖',
      conflictLocalLabel: '本地版本',
      conflictIncomingLabel: '导入版本',
      importAction: '执行离线包导入',
      importBlockedAlert: '当前交换包未满足安全前置条件，已阻止导入。',
      importSuccess: (pkgId) => `已完成离线包 ${pkgId} 导入，冲突项按“保留双方”处理，重复导入将自动幂等跳过。`,
      importIdempotentBadge: '该包已按 packageId 幂等应用',
      deliveryTitle: '交付中心预检（H07 / H14）',
      recipientLabel: '交付接收方',
      recipientPlaceholder: '输入接收单位或审查组名称',
      outputModeLabel: '交付输出形态',
      outputModes: {
        zip: '压缩归档包（ZIP）',
        folder: '结构化交付目录（Folder）',
      },
      autoSendDisabledBadge: '禁止自动外发（仅本地生成）',
      privateBlockedLabel: '待拦截私密来源数量',
      revokedBlockedLabel: '已撤权来源数量',
      missingBytesLabel: '缺失字节原件数量',
      missingFinalsCount: (count) => `缺失定稿：${count}`,
      duplicatesCount: (count) => `重名冲突：${count}`,
      preflightPassBadge: '预检通过，可生成本地交付包',
      preflightBlockedAlert: '交付预检未通过：存在私密/撤权来源、缺失定稿或接收方为空，已阻止生成。',
      missingBytesWarning: '存在缺失字节的条目：生成清单不会宣称“可完整复现”。',
      runDeliveryAction: '生成本地交付包',
      deliverySuccess: (recipient, mode) => `已为「${recipient}」生成本地交付包（${mode}），未执行任何自动外发。`,
      reportTitle: '周期汇总与报表导出（H08）',
      periodLabel: '统计周期',
      periods: {
        weekly: '周报（Weekly）',
        monthly: '月报（Monthly）',
        custom: '自定义周期（Custom）',
      },
      customFromLabel: '起始日期',
      customToLabel: '结束日期',
      formatLabel: '报表格式',
      formats: {
        csv: 'CSV 表格',
        markdown: 'Markdown 汇总',
        html: '离线 HTML 报告',
        excel_xml: 'Excel XML 工作簿',
        pdf_summary: 'PDF 交付摘要',
      },
      generateReportAction: '生成离线报表',
      reportSuccess: (format, period) => `已本地生成 ${period} 汇总报表（格式：${format}）。`,
    },
    freezeSection: {
      freezeTitle: '项目冻结与完整归档（H09）',
      frozenBadge: '已冻结（禁止织档写入）',
      writableBadge: '可写入状态',
      freezeAction: '冻结项目',
      unfreezeAction: '解除冻结',
      freezePolicyNotice: '冻结仅阻止织档内部写入操作；冻结与解冻均不改写操作系统文件权限。',
      osPermissionsPreservedBadge: '解冻保持系统原权限',
      archiveRestorableBadge: '归档可在空环境独立恢复',
      openBlockersTitle: (count) => `未闭环阻断项（${count}）`,
      openBlockersEmpty: '当前无未闭环阻断项。',
      externalDepsTitle: (count) => `外部依赖核对（${count}）`,
      runArchiveCheckAction: '执行完整归档自检',
      archiveCheckSuccess: '完整归档自检通过：清单与引用在空环境中可独立恢复。',
      portableTitle: '便携模式与外置盘守护（H10）',
      portableEnabledLabel: '启用便携目录模式',
      driveConnectedLabel: '外置便携介质已连接',
      driveLabelText: (label) => `当前便携卷标：${label}`,
      portableConnectedBadge: '便携盘在线',
      portableDisconnectedBadge: '便携盘已断开（写入已停）',
      portableStoppedAlert: '检测到便携介质断开：已停止一切写入以防损坏数据库。',
      noCredentialCopyNotice: '便携迁移严禁复制本地凭据或系统密钥链条目。',
      macReauthNotice: '在 macOS 上独立迁移便携目录后，首次打开必须重新授予目录访问权限。',
    },
    formatsSection: {
      formatsTitle: '7 类织档专属格式注册表（H11 / H12）',
      noGenericHijackNotice: '仅注册 7 类 .fw* 专属后缀，绝不劫持 PDF/DWG/DOCX 等通用文件关联。',
      versionLabel: (current, max) => `格式版本 v${current}（当前最高支持 v${max}）`,
      compatibleBadge: '兼容可读写',
      unknownFutureReadOnlyBadge: '未知高版本 · 仅只读降级',
      corruptedRejectedBadge: '损坏包 · 已拒绝打开',
      toggleCorruptedAction: '模拟损坏包拦截',
      restoreFormatAction: '恢复正常校验',
      formatDescriptions: {
        '.fwspace': '织档工作空间配置包',
        '.fwproject': '织档项目记录与交换包',
        '.fwcanvas': '独立可视化画布文件',
        '.fwtemplate': '可复用目录与项目模板包',
        '.fwbackup': '校验型离线备份归档包',
        '.fwtheme': '纯变量无脚本主题包',
        '.fwplugin': '离线扩展清单包',
      },
      crossModuleTitle: '跨模块检索与报表一致汇总（H13）',
      spaceFilterLabel: '当前隔离空间',
      moduleFilterLabel: '按模块筛选',
      moduleAll: '全部 8 个已验证模块',
      searchLabel: '跨模块关键词',
      searchPlaceholder: '搜索标题、记录编号或节点类型…',
      nodeKindCountBadge: (count) => `已覆盖 ${count} 类节点`,
      parityMatchedBadge: (count) => `检索与报表口径一致（${count} 条）`,
      parityMismatchBadge: '检索与报表口径存在差异',
      hiddenIsolationNotice: (otherSpace, redacted) =>
        `空间隔离与脱敏生效中：已隐藏其他空间 ${otherSpace} 条、已脱敏记录 ${redacted} 条。`,
      lockedCrossModuleNotice: '工作区已锁定，跨模块检索与报表汇总内容已全部屏蔽。',
      emptyResults: '当前筛选条件下无可见汇总记录。',
      sourceRecordLabel: (id) => `来源记录：${id}`,
      modules: {
        versions: '版本定稿',
        reviews: '审查闭环',
        library: '资料库',
        knowledge: '知识库',
        backup_health: '备份健康',
        delivery: '交付中心',
        timeline: '过程时间线',
        workbench: '日常工作台',
      },
    },
  },
  en: {
    title: 'Delivery, Encryption & Offline Archive Hub',
    tablistLabel: 'Delivery and encryption sections',
    languageToggle: '中文',
    lockedBanner:
      'Workspace locked: all 6 derived surfaces are isolated, stale responses are blocked, and unlock requires re-authentication.',
    frozenBanner:
      'Project frozen: FolderWeave write actions are blocked while OS file permissions remain untouched.',
    portableDisconnectedBanner:
      'Portable drive disconnected: all writes have stopped immediately.',
    tabs: {
      crypto: 'Encryption & Lock',
      backup: 'Backup & Restore',
      exchange: 'Exchange & Delivery',
      freeze: 'Freeze, Archive & Portable',
      formats: 'Formats & Cross-Module',
    },
    cryptoSection: {
      title: 'Local Encryption & App Lock (H02 / H03)',
      encryptionLabel: 'Enable local project encryption (OFF by default)',
      appLockLabel: 'Enable app lock (OFF by default)',
      defaultOffBadge: 'OFF by default',
      enabledBadge: 'Enabled',
      noOnlineRecoveryNotice:
        'No online key recovery exists: lost passphrases cannot be recovered remotely. Store your key offline.',
      noOriginalModificationNotice:
        'Local encryption covers FolderWeave metadata and derived surfaces only and never modifies original files.',
      triggersTitle: 'Auto-lock triggers',
      triggers: {
        manual: 'Manual lock',
        idle: 'Idle timeout lock',
        screen_lock: 'OS screen lock',
      },
      lockStatusTitle: 'Lock status & derived surface isolation',
      lockedStateBadge: 'Locked',
      unlockedStateBadge: 'Unlocked',
      staleBlockedBadge: 'Stale async responses blocked',
      reauthRequiredBadge: 'Re-auth required on unlock',
      lockNowAction: 'Lock workspace now',
      passphraseLabel: 'Unlock passphrase',
      passphrasePlaceholder: 'Enter local passphrase (demo key: weave-key)',
      unlockAction: 'Verify & unlock',
      wrongKeyAlert: (attempts) =>
        `Wrong passphrase (${attempts} rejected): access denied with zero derived data leak.`,
      unlockSuccess: 'Passphrase verified; workspace unlocked after re-authentication.',
      lockSuccess: 'Workspace locked; all 6 derived surfaces are isolated and stale responses blocked.',
      derivedSurfacesTitle: '6 derived surfaces covered on lock',
      derivedSurfaceLocked: 'Isolated & locked',
      derivedSurfaceActive: 'Unlocked',
      derivedSurfaces: {
        attachments: 'Managed attachments',
        snapshots: 'Snapshots',
        fulltext_index: 'Full-text index',
        preview_cache: 'Preview cache',
        temp_outputs: 'Temp outputs',
        task_handles: 'Task handles',
      },
    },
    backupSection: {
      title: 'Local Backup & Verified Restore (H04)',
      autoBackupLabel: 'Enable scheduled auto-backup (OFF by default)',
      autoBackupDefaultOffBadge: 'Auto-backup OFF by default',
      autoBackupOnBadge: 'Auto-backup ON',
      dailyKeepLabel: 'Daily retention count',
      weeklyKeepLabel: 'Weekly retention count',
      projectRootLabel: 'Project root directory',
      targetPathLabel: 'Backup destination (must be outside project directory)',
      targetPathPlaceholder: 'e.g. /Volumes/BackupDisk/FolderWeaveBackups',
      encryptedBackupBadge: 'Encrypted project stays encrypted',
      plainBackupBadge: 'Standard SHA-256 verified backup',
      encryptedPolicyNotice:
        'Backups of encrypted projects always remain encrypted and are never downgraded to plaintext.',
      pathValidBadge: 'Destination outside project directory',
      pathInsideProjectAlert:
        'Backup destination inside the project directory is forbidden. Choose an external folder or drive.',
      pathEmptyAlert: 'Please enter a valid backup destination path.',
      runBackupAction: 'Create verified backup',
      verifyAction: 'Re-verify SHA-256',
      backupCreatedFeedback: (id) => `Created and verified local backup ${id} (SHA-256 matched).`,
      recordsTitle: 'Backup records & SHA-256 verification',
      hashLabel: 'SHA-256',
      verifiedBadge: 'SHA-256 verified',
      unverifiedBadge: 'Unverified',
      outsideProjectBadge: 'Outside project',
    },
    exchangeSection: {
      exchangeTitle: 'Offline Exchange & Incremental Packages (H05 / H06)',
      packageKindLabel: 'Package mode',
      kindFull: 'Full offline package (.fwproject)',
      kindIncremental: 'Incremental package (common baseline required)',
      packageIdLabel: 'Package ID (idempotency key)',
      baselineIdLabel: 'Common baseline ID',
      baselineRequiredAlert:
        'Incremental packages require a common baseline ID; delivery diffs cannot substitute incremental packages.',
      recoveryCopyLabel: 'Pre-import recovery copy ready',
      sourceChangedLabel: 'Simulate source change during pack (halts pack)',
      deliveryDiffLabel: 'Mark as delivery diff only (blocked for incremental)',
      diffAdded: (count) => `Added ${count}`,
      diffModified: (count) => `Modified ${count}`,
      diffDeleted: (count) => `Deleted ${count}`,
      conflictsTitle: (count) => `Conflict preview (${count})`,
      conflictStrategyBadge: 'Keep both · never overwrite',
      conflictLocalLabel: 'Local copy',
      conflictIncomingLabel: 'Incoming copy',
      importAction: 'Import offline package',
      importBlockedAlert: 'Exchange package preflight failed; import is blocked.',
      importSuccess: (pkgId) =>
        `Imported package ${pkgId} with keep-both conflict preservation; duplicate imports are idempotent.`,
      importIdempotentBadge: 'Applied idempotently by packageId',
      deliveryTitle: 'Delivery Center Preflight (H07 / H14)',
      recipientLabel: 'Delivery recipient',
      recipientPlaceholder: 'Enter recipient organization or review board',
      outputModeLabel: 'Output mode',
      outputModes: {
        zip: 'Archive bundle (ZIP)',
        folder: 'Structured folder',
      },
      autoSendDisabledBadge: 'Auto-send disabled (local output only)',
      privateBlockedLabel: 'Private blocked sources',
      revokedBlockedLabel: 'Revoked sources',
      missingBytesLabel: 'Missing-byte originals',
      missingFinalsCount: (count) => `Missing finals: ${count}`,
      duplicatesCount: (count) => `Duplicates: ${count}`,
      preflightPassBadge: 'Preflight passed — ready to generate locally',
      preflightBlockedAlert:
        'Delivery preflight blocked: resolve private/revoked sources, missing finals, or empty recipient first.',
      missingBytesWarning:
        'Items with missing bytes detected: manifest will never claim full reproducibility.',
      runDeliveryAction: 'Generate local delivery package',
      deliverySuccess: (recipient, mode) =>
        `Generated local delivery package for "${recipient}" (${mode}) with zero auto-send.`,
      reportTitle: 'Period Reports & Export (H08)',
      periodLabel: 'Report period',
      periods: {
        weekly: 'Weekly',
        monthly: 'Monthly',
        custom: 'Custom range',
      },
      customFromLabel: 'Start date',
      customToLabel: 'End date',
      formatLabel: 'Report format',
      formats: {
        csv: 'CSV table',
        markdown: 'Markdown summary',
        html: 'Offline HTML report',
        excel_xml: 'Excel XML workbook',
        pdf_summary: 'PDF summary',
      },
      generateReportAction: 'Generate offline report',
      reportSuccess: (format, period) => `Generated ${period} report locally (${format}).`,
    },
    freezeSection: {
      freezeTitle: 'Project Freeze & Full Archive (H09)',
      frozenBadge: 'Frozen (weave writes blocked)',
      writableBadge: 'Writable',
      freezeAction: 'Freeze project',
      unfreezeAction: 'Unfreeze project',
      freezePolicyNotice:
        'Freezing blocks FolderWeave writes only; freezing and unfreezing never alter OS file permissions.',
      osPermissionsPreservedBadge: 'Unfreeze preserves OS permissions',
      archiveRestorableBadge: 'Restorable in empty environment',
      openBlockersTitle: (count) => `Open blockers (${count})`,
      openBlockersEmpty: 'No open blockers.',
      externalDepsTitle: (count) => `External dependencies (${count})`,
      runArchiveCheckAction: 'Run full archive check',
      archiveCheckSuccess: 'Full archive check passed: package is restorable in an empty environment.',
      portableTitle: 'Portable Mode & Drive Guard (H10)',
      portableEnabledLabel: 'Enable portable mode',
      driveConnectedLabel: 'Portable drive connected',
      driveLabelText: (label) => `Portable volume: ${label}`,
      portableConnectedBadge: 'Portable drive online',
      portableDisconnectedBadge: 'Drive disconnected (writes stopped)',
      portableStoppedAlert: 'Portable drive disconnected: all write operations stopped immediately.',
      noCredentialCopyNotice: 'Portable migration never copies local credentials or keychain secrets.',
      macReauthNotice: 'Independent migration on macOS requires re-authorizing folder access on first open.',
    },
    formatsSection: {
      formatsTitle: '7 Exclusive .fw* Format Registry (H11 / H12)',
      noGenericHijackNotice:
        'Only the 7 exclusive .fw* extensions are registered; generic file associations are never hijacked.',
      versionLabel: (current, max) => `Version v${current} (supported max v${max})`,
      compatibleBadge: 'Compatible (read/write)',
      unknownFutureReadOnlyBadge: 'Unknown future version · read-only',
      corruptedRejectedBadge: 'Corrupted package · rejected',
      toggleCorruptedAction: 'Simulate corrupted package',
      restoreFormatAction: 'Restore healthy state',
      formatDescriptions: {
        '.fwspace': 'FolderWeave space container',
        '.fwproject': 'Project record & exchange package',
        '.fwcanvas': 'Standalone visual canvas file',
        '.fwtemplate': 'Reusable directory & project template',
        '.fwbackup': 'Verified offline backup archive',
        '.fwtheme': 'Script-free token theme bundle',
        '.fwplugin': 'Offline plugin manifest bundle',
      },
      crossModuleTitle: 'Cross-Module Search & Report Parity (H13)',
      spaceFilterLabel: 'Active isolated space',
      moduleFilterLabel: 'Module filter',
      moduleAll: 'All 8 verified modules',
      searchLabel: 'Cross-module query',
      searchPlaceholder: 'Search title, record ID, or node kind…',
      nodeKindCountBadge: (count) => `${count} node kinds covered`,
      parityMatchedBadge: (count) => `Search & report parity matched (${count})`,
      parityMismatchBadge: 'Search & report parity mismatch',
      hiddenIsolationNotice: (otherSpace, redacted) =>
        `Space isolation & redaction active: ${otherSpace} other-space items and ${redacted} redacted items hidden.`,
      lockedCrossModuleNotice:
        'Workspace is locked: cross-module search and report summaries are hidden.',
      emptyResults: 'No visible summary items match the current filter.',
      sourceRecordLabel: (id) => `Source record: ${id}`,
      modules: {
        versions: 'Versions',
        reviews: 'Reviews',
        library: 'Library',
        knowledge: 'Knowledge',
        backup_health: 'Backup health',
        delivery: 'Delivery',
        timeline: 'Timeline',
        workbench: 'Workbench',
      },
    },
  },
}
