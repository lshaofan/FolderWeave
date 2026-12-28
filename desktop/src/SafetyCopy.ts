import type { HealthIssueKind, OutputTarget } from './bridge/safety'

export type SafetyLanguage = 'zh' | 'en'

export type HealthKindCopy = {
  title: string
  hint: string
  tone: 'warning' | 'danger' | 'neutral'
}

export type SafetyWords = {
  title: string
  tablistLabel: string
  languageToggle: string
  readonlyBanner: string
  tabs: {
    snapshots: string
    health: string
    history: string
    output: string
  }
  snapshots: {
    restoreTitle: string
    noOverwriteNotice: string
    snapshotIdLabel: string
    snapshotIdPlaceholder: string
    destNameLabel: string
    destNamePlaceholder: string
    restoreAction: string
    restoring: string
    restoreEmptyError: string
    restoreInvalidError: string
    restoreSameNameError: string
    restoreSnapshotIdError: string
    restoreSuccess: (destName: string) => string
    policyTitle: string
    policyLoading: string
    autoEnabledLabel: string
    autoDefaultHint: string
    autoOn: string
    autoOff: string
    quotaGroupTitle: string
    projectLimitGbLabel: string
    fileLimitMbLabel: string
    maxPerFileLabel: string
    retentionDaysLabel: string
    triggersGroupTitle: string
    onStableSave: string
    periodicMinutesLabel: string
    onSetFinal: string
    onDelivery: string
    beforeHighRiskOp: string
    protectedNotice: string
    savePolicy: string
    savingPolicy: string
    policySaved: string
    policyInvalidQuota: string
  }
  health: {
    title: string
    runCheck: string
    checking: string
    issueCount: (count: string) => string
    noIssues: string
    reclaimableLabel: (size: string) => string
    noAutoDeleteNotice: string
    targetIdLabel: (id: string) => string
    referencesLabel: (count: string) => string
    actionFeedback: (actionLabel: string, targetLabel: string) => string
    kinds: Record<HealthIssueKind, HealthKindCopy>
    actions: Record<string, string>
  }
  history: {
    trashTitle: string
    trashLoading: string
    trashRetention: (days: string) => string
    trashDeleteDisabled: string
    trashDeleteAllowed: string
    trashDeleteButton: string
    trashRestoreButton: string
    trashEmpty: string
    trashSourceSystem: string
    trashSourceManaged: string
    trashRestoreQueued: (label: string) => string
    historiesTitle: string
    historiesLoading: string
    refresh: string
    editUndoTitle: string
    editUndoScope: string
    editUndoLifecycle: string
    fileOpTitle: string
    fileOpScope: string
    fileOpLifecycle: string
    businessTitle: string
    businessScope: string
    businessLifecycle: string
    entryCount: (count: string) => string
  }
  output: {
    title: string
    runCheck: string
    checking: string
    targetLabel: string
    targets: Record<OutputTarget, string>
    excludePrivateLabel: string
    excludeInternalLabel: string
    stripAbsolutePathLabel: string
    stripGpsLabel: string
    stripInternalNotesLabel: string
    blockedBanner: string
    allowedBanner: string
    blockedReasonsTitle: string
    excludedCount: (count: string) => string
    strippedTitle: string
    strippedEmpty: string
    confirmOutput: string
    blockedDisabledReason: string
    confirmedFeedback: string
    reasonLabels: Record<string, string>
    metadataLabels: Record<string, string>
  }
  errors: Record<string, string>
  loadFailed: string
  saveFailed: string
  actionFailed: string
}

export const safetyCopy: Record<SafetyLanguage, SafetyWords> = {
  zh: {
    title: '安全文件管理中心',
    tablistLabel: '安全文件管理分区',
    languageToggle: 'EN',
    readonlyBanner: '当前为只读或资料整理模式，禁止修改策略或写入磁盘原件。',
    tabs: {
      snapshots: '快照恢复与配额',
      health: '重复与健康检查',
      history: '回收站与三类历史',
      output: '输出前隐私预检',
    },
    snapshots: {
      restoreTitle: '另存恢复快照',
      noOverwriteNotice: '另存为新文件，绝不覆盖原件。',
      snapshotIdLabel: '快照编号',
      snapshotIdPlaceholder: '例如：snap-001',
      destNameLabel: '另存新文件名',
      destNamePlaceholder: '例如：方案_恢复副本.pdf',
      restoreAction: '另存为新文件',
      restoring: '正在另存恢复…',
      restoreEmptyError: '请输入新文件名。',
      restoreInvalidError: '文件名不能包含路径分隔符、控制字符或相对路径。',
      restoreSameNameError: '新文件名不能与原件重名，请另起名称以免覆盖原件。',
      restoreSnapshotIdError: '请选择或输入快照编号。',
      restoreSuccess: (destName) => `已另存为「${destName}」，原件未改动。`,
      policyTitle: '自动快照与空间配额',
      policyLoading: '正在读取快照策略…',
      autoEnabledLabel: '启用自动快照',
      autoDefaultHint: '默认关闭，仅在明确启用后按触发条件创建。',
      autoOn: '自动快照已开启',
      autoOff: '自动快照已关闭',
      quotaGroupTitle: '容量与保留限额',
      projectLimitGbLabel: '单项目上限 (GB)',
      fileLimitMbLabel: '单文件上限 (MB)',
      maxPerFileLabel: '每文件最多保留 (个)',
      retentionDaysLabel: '自动保留期限 (天)',
      triggersGroupTitle: '自动触发条件',
      onStableSave: '稳定保存后触发',
      periodicMinutesLabel: '定时周期 (分钟，0 为关闭)',
      onSetFinal: '设为定稿时触发',
      onDelivery: '交付前触发',
      beforeHighRiskOp: '高风险操作前触发',
      protectedNotice: '手动、定稿与交付快照为受保护项，达到配额时永不自动清理；仅清理符合规则的自动快照。',
      savePolicy: '保存快照策略',
      savingPolicy: '正在保存…',
      policySaved: '快照策略已保存。',
      policyInvalidQuota: '请填写有效的正数限额与非负周期。',
    },
    health: {
      title: '重复文件与八类健康检查',
      runCheck: '重新检查',
      checking: '正在执行健康检查…',
      issueCount: (count) => `发现 ${count} 项待核对`,
      noIssues: '未发现健康异常',
      reclaimableLabel: (size) => `可释放空间 ${size}`,
      noAutoDeleteNotice: '禁止自动删除原件，所有重复项与异常均须人工复核后处理。',
      targetIdLabel: (id) => `标识 ${id}`,
      referencesLabel: (count) => `被引用 ${count} 次`,
      actionFeedback: (actionLabel, targetLabel) => `已发起「${actionLabel}」：${targetLabel}`,
      kinds: {
        missing: {
          title: '原件失联',
          hint: '原路径未找到文件，可重新定位并保留管理记录。',
          tone: 'danger',
        },
        volumeOffline: {
          title: '卷离线（不误判丢失）',
          hint: '外接盘或共享卷暂未挂载，保留原记录与引用，不按丢失删除。',
          tone: 'warning',
        },
        replaced: {
          title: '原件替换',
          hint: '文件内容或元信息已外部变动，请核对后决定是否保留记录。',
          tone: 'warning',
        },
        brokenReference: {
          title: '坏引用',
          hint: '画布或目录引用失去指向目标，可重新连接至有效文件。',
          tone: 'danger',
        },
        missingFinal: {
          title: '定稿缺失',
          hint: '版本组当前定稿不可用，不自动替用户切换定稿版本。',
          tone: 'danger',
        },
        corruptedSnapshot: {
          title: '快照损坏',
          hint: '快照正文摘要核验异常，请检查底层存储并重新核验。',
          tone: 'danger',
        },
        duplicate: {
          title: '重复文件',
          hint: '按大小与内容识别出重复副本，请先核对引用，由用户选择保留项。',
          tone: 'warning',
        },
        indexAnomaly: {
          title: '索引异常',
          hint: '本地检索或摘要索引不一致，重建索引不改动原件。',
          tone: 'neutral',
        },
      },
      actions: {
        reconnect: '重新定位',
        waitVolume: '等待卷接入',
        review: '核对变动',
        selectFinal: '重选定稿',
        verify: '核验快照',
        reviewDuplicates: '核对重复项',
        rebuildIndex: '重建索引',
      },
    },
    history: {
      trashTitle: '统一回收站',
      trashLoading: '正在读取回收站状态…',
      trashRetention: (days) => `保留 ${days} 天`,
      trashDeleteDisabled: '当前无法可靠恢复，已禁止删除原件。',
      trashDeleteAllowed: '支持原位或另选位置恢复，保留关联且同名不覆盖。',
      trashDeleteButton: '移到回收站',
      trashRestoreButton: '恢复文件',
      trashEmpty: '回收站暂无文件。',
      trashSourceSystem: '系统回收站',
      trashSourceManaged: '织档托管',
      trashRestoreQueued: (label) => `已发起恢复「${label}」（同名不覆盖）。`,
      historiesTitle: '三类历史分区',
      historiesLoading: '正在读取历史计数…',
      refresh: '刷新记录',
      editUndoTitle: '编辑撤销历史',
      editUndoScope: '画布节点排版、样式与关系调整；仅当前编辑栈撤销，不改动磁盘原件。',
      editUndoLifecycle: '编辑会话',
      fileOpTitle: '可恢复磁盘操作日志',
      fileOpScope: '新建、复制、改名、移动、批量编号与本地整理规则执行记录；支持重启后逆序安全撤销。',
      fileOpLifecycle: '持久可撤销',
      businessTitle: '业务活动时间线',
      businessScope: '定稿、审查、交付与项目里程碑事件；画布拖动不记入业务时间线。',
      businessLifecycle: '业务审计',
      entryCount: (count) => `${count} 条记录`,
    },
    output: {
      title: '统一输出前隐私预检',
      runCheck: '执行输出预检',
      checking: '正在执行隐私预检…',
      targetLabel: '输出入口',
      targets: {
        copy: '复制副本',
        export: '导出文件',
        delivery: '生成交付包',
        print: '打印输出',
        convert: '格式转换',
        report: '导出报告',
      },
      excludePrivateLabel: '默认排除私密对象与未获权来源',
      excludeInternalLabel: '排除内部可见内容',
      stripAbsolutePathLabel: '脱敏绝对路径',
      stripGpsLabel: '脱敏 GPS 定位信息',
      stripInternalNotesLabel: '脱敏内部备注',
      blockedBanner: '已拦截输出：存在私密引用或未满足输出策略。',
      allowedBanner: '输出预检通过，可继续输出。',
      blockedReasonsTitle: '拦截原因',
      excludedCount: (count) => `已自动排除 ${count} 项`,
      strippedTitle: '脱敏字段清单',
      strippedEmpty: '无需脱敏字段。',
      confirmOutput: '确认执行输出',
      blockedDisabledReason: '预检未通过，已禁用输出按钮。',
      confirmedFeedback: '已按当前脱敏策略提交输出。',
      reasonLabels: {
        PRIVATE_REFERENCE_LEAK: '检测到普通节点引用私密对象，存在私密引用泄露风险（PRIVATE_REFERENCE_LEAK）',
        PERMISSION_REVOKED: '预演后权限已撤销，拒绝继续输出（PERMISSION_REVOKED）',
        DESTINATION_PREEMPTED: '输出目标已被外部占用，拒绝覆盖（DESTINATION_PREEMPTED）',
        REVOKED_OR_UNKNOWN_SOURCE: '检测到来源目录离线、已撤权或未知，拒绝继续输出（REVOKED_OR_UNKNOWN_SOURCE）',
        TARGET_OCCUPIED: '输出目标路径已存在，拒绝覆盖原件（TARGET_OCCUPIED）',
      },
      metadataLabels: {
        absolutePath: '绝对路径（absolutePath）',
        gps: 'GPS 定位元数据（gps）',
        internalNotes: '内部备注（internalNotes）',
      },
    },
    errors: {
      UNSUPPORTED_VERSION: '宿主协议版本不兼容，请升级桌面宿主后重试。',
      STALE_SESSION: '当前会话已过期，请重新打开项目。',
      SESSION_EXPIRED: '当前会话已过期，请重新打开项目。',
      INVALID_DEST_NAME: '新文件名不合法，不能包含路径分隔符或控制字符。',
      INVALID_SNAPSHOT_ID: '请选择有效的快照编号。',
      DESTINATION_EXISTS: '目标文件名已存在，未覆盖任何原件，请更换新文件名。',
      READ_ONLY: '当前只读或缺少写入授权，无法执行此操作。',
      PERMISSION_DENIED: '缺少对应目录的本地授权，操作已拒绝。',
      ACCESS_DENIED: '缺少对应目录的本地访问权限，操作已拒绝。',
      IDENTITY_CHANGED: '关联目录内容或身份已变化，请返回项目重新核对目录绑定。',
      READ_FAILED: '读取本地目录数据失败，请检查磁盘或权限后重试。',
      INVALID_PROJECT: '当前项目不存在或尚未初始化，请返回工作台刷新后重试。',
      STALE_REVISION: '目录状态已更新，请刷新重试。',
      STALE_PAGE: '当前目录视图已失效，请重新打开目录或刷新重试。',
      STALE_CURSOR: '当前目录视图已失效，请重新打开目录或刷新重试。',
      NOT_FOUND: '未找到对应的数据记录，请刷新重试。',
      STORAGE_ERROR: '读取本地工作空间数据失败，请检查存储后重试。',
    },
    loadFailed: '读取数据失败，请刷新重试。',
    saveFailed: '保存失败，请核对输入后重试。',
    actionFailed: '操作未能完成，请重试。',
  },
  en: {
    title: 'Safety File Center',
    tablistLabel: 'Safety file management sections',
    languageToggle: '中文',
    readonlyBanner: 'Read-only or organize mode: policy edits and disk writes are disabled.',
    tabs: {
      snapshots: 'Snapshots & Quota',
      health: 'Duplicates & Health',
      history: 'Trash & Histories',
      output: 'Output Privacy Guard',
    },
    snapshots: {
      restoreTitle: 'Restore snapshot as new file',
      noOverwriteNotice: 'Saves as a new file and never overwrites the original.',
      snapshotIdLabel: 'Snapshot ID',
      snapshotIdPlaceholder: 'e.g. snap-001',
      destNameLabel: 'New file name',
      destNamePlaceholder: 'e.g. plan_restored_copy.pdf',
      restoreAction: 'Save as new file',
      restoring: 'Restoring…',
      restoreEmptyError: 'Enter a new file name.',
      restoreInvalidError: 'File name cannot contain path separators, control characters, or relative segments.',
      restoreSameNameError: 'New file name must differ from the original to avoid overwriting.',
      restoreSnapshotIdError: 'Select or enter a snapshot ID.',
      restoreSuccess: (destName) => `Saved as "${destName}" — original untouched.`,
      policyTitle: 'Auto snapshots & quota policy',
      policyLoading: 'Loading snapshot policy…',
      autoEnabledLabel: 'Enable automatic snapshots',
      autoDefaultHint: 'Off by default; runs only when explicitly enabled.',
      autoOn: 'Auto snapshots on',
      autoOff: 'Auto snapshots off',
      quotaGroupTitle: 'Storage & retention limits',
      projectLimitGbLabel: 'Project limit (GB)',
      fileLimitMbLabel: 'Per-file limit (MB)',
      maxPerFileLabel: 'Max per file',
      retentionDaysLabel: 'Retention (days)',
      triggersGroupTitle: 'Automatic triggers',
      onStableSave: 'After stable save',
      periodicMinutesLabel: 'Periodic interval (minutes, 0 = off)',
      onSetFinal: 'When marked final',
      onDelivery: 'Before delivery',
      beforeHighRiskOp: 'Before high-risk file operation',
      protectedNotice: 'Manual, final, and delivery snapshots are protected and are never auto-pruned at quota; only eligible automatic snapshots are cleaned.',
      savePolicy: 'Save snapshot policy',
      savingPolicy: 'Saving…',
      policySaved: 'Snapshot policy saved.',
      policyInvalidQuota: 'Enter positive limits and a non-negative interval.',
    },
    health: {
      title: 'Duplicates & 8-category health check',
      runCheck: 'Run check again',
      checking: 'Running health check…',
      issueCount: (count) => `${count} issues to review`,
      noIssues: 'No health issues detected',
      reclaimableLabel: (size) => `Reclaimable space ${size}`,
      noAutoDeleteNotice: 'Never auto-deletes originals; duplicates and anomalies require manual review.',
      targetIdLabel: (id) => `ID ${id}`,
      referencesLabel: (count) => `${count} references`,
      actionFeedback: (actionLabel, targetLabel) => `Started "${actionLabel}" for ${targetLabel}`,
      kinds: {
        missing: {
          title: 'Missing original',
          hint: 'File not found at recorded path; reconnect while keeping metadata.',
          tone: 'danger',
        },
        volumeOffline: {
          title: 'Volume offline (not missing)',
          hint: 'External or shared volume is offline; records stay intact and are not marked lost.',
          tone: 'warning',
        },
        replaced: {
          title: 'Original replaced',
          hint: 'File changed outside FolderWeave; review before updating records.',
          tone: 'warning',
        },
        brokenReference: {
          title: 'Broken reference',
          hint: 'Canvas or folder reference lost its target; reconnect to a valid file.',
          tone: 'danger',
        },
        missingFinal: {
          title: 'Missing final',
          hint: 'Version group final is unavailable; FolderWeave never swaps final automatically.',
          tone: 'danger',
        },
        corruptedSnapshot: {
          title: 'Corrupted snapshot',
          hint: 'Snapshot digest check failed; inspect storage and re-verify.',
          tone: 'danger',
        },
        duplicate: {
          title: 'Duplicate files',
          hint: 'Matched by size and content; review references and choose what to keep.',
          tone: 'warning',
        },
        indexAnomaly: {
          title: 'Index anomaly',
          hint: 'Local search or content index drifted; rebuilding never edits originals.',
          tone: 'neutral',
        },
      },
      actions: {
        reconnect: 'Reconnect',
        waitVolume: 'Wait for volume',
        review: 'Review change',
        selectFinal: 'Select final',
        verify: 'Verify snapshot',
        reviewDuplicates: 'Review duplicates',
        rebuildIndex: 'Rebuild index',
      },
    },
    history: {
      trashTitle: 'Unified trash',
      trashLoading: 'Loading trash summary…',
      trashRetention: (days) => `${days}-day retention`,
      trashDeleteDisabled: 'Reliable recovery is unavailable — deleting originals is disabled.',
      trashDeleteAllowed: 'Supports restoring to original or chosen location without overwriting.',
      trashDeleteButton: 'Move to trash',
      trashRestoreButton: 'Restore file',
      trashEmpty: 'Trash is empty.',
      trashSourceSystem: 'System trash',
      trashSourceManaged: 'Managed trash',
      trashRestoreQueued: (label) => `Restore queued for "${label}" (no overwrite).`,
      historiesTitle: 'Three-part history',
      historiesLoading: 'Loading history summary…',
      refresh: 'Refresh',
      editUndoTitle: 'Edit undo history',
      editUndoScope: 'Canvas layout, styling, and link edits; session-only undo without touching disk files.',
      editUndoLifecycle: 'Session stack',
      fileOpTitle: 'Recoverable file operation log',
      fileOpScope: 'Create, copy, rename, move, batch numbering, and local rules; safely reversible after restart.',
      fileOpLifecycle: 'Persistent undo',
      businessTitle: 'Business activity timeline',
      businessScope: 'Final sign-off, review, delivery, and project milestones; canvas drags are excluded.',
      businessLifecycle: 'Activity feed',
      entryCount: (count) => `${count} entries`,
    },
    output: {
      title: 'Unified output privacy guard',
      runCheck: 'Run privacy preflight',
      checking: 'Checking output privacy…',
      targetLabel: 'Output target',
      targets: {
        copy: 'Copy',
        export: 'Export',
        delivery: 'Delivery package',
        print: 'Print',
        convert: 'Convert',
        report: 'Report',
      },
      excludePrivateLabel: 'Exclude private objects & unverified sources',
      excludeInternalLabel: 'Exclude internal-only content',
      stripAbsolutePathLabel: 'Strip absolute paths',
      stripGpsLabel: 'Strip GPS metadata',
      stripInternalNotesLabel: 'Strip internal notes',
      blockedBanner: 'Output blocked: private reference leak or policy violation detected.',
      allowedBanner: 'Privacy preflight passed — ready to export.',
      blockedReasonsTitle: 'Blocked reasons',
      excludedCount: (count) => `${count} excluded`,
      strippedTitle: 'Stripped metadata fields',
      strippedEmpty: 'No metadata fields stripped.',
      confirmOutput: 'Confirm output',
      blockedDisabledReason: 'Output disabled while preflight is blocked.',
      confirmedFeedback: 'Output submitted with active redaction policy.',
      reasonLabels: {
        PRIVATE_REFERENCE_LEAK: 'Private object referenced by a public node (PRIVATE_REFERENCE_LEAK)',
        PERMISSION_REVOKED: 'Permission was revoked after preview (PERMISSION_REVOKED)',
        DESTINATION_PREEMPTED: 'Destination occupied externally; overwrite blocked (DESTINATION_PREEMPTED)',
        REVOKED_OR_UNKNOWN_SOURCE: 'Source folder is offline, revoked, or unknown; output blocked (REVOKED_OR_UNKNOWN_SOURCE)',
        TARGET_OCCUPIED: 'Output target already exists; overwrite blocked (TARGET_OCCUPIED)',
      },
      metadataLabels: {
        absolutePath: 'Absolute path (absolutePath)',
        gps: 'GPS metadata (gps)',
        internalNotes: 'Internal notes (internalNotes)',
      },
    },
    errors: {
      UNSUPPORTED_VERSION: 'Host protocol version is unsupported. Update the desktop host and try again.',
      STALE_SESSION: 'Session expired. Reopen the project and try again.',
      SESSION_EXPIRED: 'Session expired. Reopen the project and try again.',
      INVALID_DEST_NAME: 'Invalid file name. Path separators and control characters are not allowed.',
      INVALID_SNAPSHOT_ID: 'Select a valid snapshot ID.',
      DESTINATION_EXISTS: 'Target file name already exists. Original untouched — choose another name.',
      READ_ONLY: 'Read-only mode or write permission missing.',
      PERMISSION_DENIED: 'Local folder permission is required for this action.',
      ACCESS_DENIED: 'Local folder access was denied.',
      IDENTITY_CHANGED: 'Linked folder identity changed. Re-verify the folder binding and try again.',
      READ_FAILED: 'Failed to read local folder data. Check storage permissions and try again.',
      INVALID_PROJECT: 'Selected project was not found or is not initialized. Refresh and try again.',
      STALE_REVISION: 'Folder state changed. Refresh and try again.',
      STALE_PAGE: 'Folder view expired. Reopen the folder or refresh and try again.',
      STALE_CURSOR: 'Folder view expired. Reopen the folder or refresh and try again.',
      NOT_FOUND: 'Requested record was not found. Refresh and try again.',
      STORAGE_ERROR: 'Could not read local workspace storage. Check storage and try again.',
    },
    loadFailed: 'Couldn’t load data. Refresh and try again.',
    saveFailed: 'Couldn’t save changes. Check your input and try again.',
    actionFailed: 'Action failed. Try again.',
  },
}

const byteUnits = ['B', 'KB', 'MB', 'GB', 'TB'] as const

export function formatSafetyBytes(bytes: number, language: SafetyLanguage): string {
  const safe = Number.isFinite(bytes) && bytes > 0 ? bytes : 0
  let value = safe
  let unitIndex = 0
  while (value >= 1024 && unitIndex < byteUnits.length - 1) {
    value /= 1024
    unitIndex++
  }
  const formatter = new Intl.NumberFormat(language, {
    maximumFractionDigits: unitIndex === 0 ? 0 : value >= 100 ? 0 : 1,
  })
  return `${formatter.format(value)} ${byteUnits[unitIndex]}`
}
