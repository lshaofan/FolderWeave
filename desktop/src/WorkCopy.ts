export type WorkLanguage = 'zh' | 'en'

export type WorkWords = {
  title: string
  tablistLabel: string
  languageToggle: string
  readonlyBanner: string
  tabs: {
    export: string
    tasks: string
    calendar: string
    review: string
  }
  exportSection: {
    canvasTitle: string
    canvasPrivacyNotice: string
    formatLabel: string
    modeLabel: string
    outputNameLabel: string
    outputNamePlaceholder: string
    excludePrivateLabel: string
    excludeInternalLabel: string
    stripPathsLabel: string
    exportAction: string
    exporting: string
    exportResultTitle: string
    excludedPrivateBadge: (count: string) => string
    excludedInternalBadge: (count: string) => string
    pathsStrippedOn: string
    pathsStrippedOff: string
    outputNameSummary: (name: string) => string
    exportSuccess: (name: string) => string
    invalidOutputNameError: string
    formats: Record<string, string>
    modes: Record<string, string>
    templateTitle: string
    templateSanitizeNotice: string
    templateKindLabel: string
    templateNameLabel: string
    templateNamePlaceholder: string
    stripRealFilesLabel: string
    stripSensitiveFieldsLabel: string
    extractAction: string
    extracting: string
    templateResultTitle: string
    realFilesStrippedOn: string
    realFilesStrippedOff: string
    sensitiveStrippedOn: string
    sensitiveStrippedOff: string
    directoriesTitle: (count: string) => string
    directoriesEmpty: string
    templateSuccess: (name: string) => string
    invalidTemplateNameError: string
    templateKinds: Record<string, string>
  }
  tasksSection: {
    progressTitle: string
    progressLoading: string
    progressDefaultNotice: string
    modeLabel: string
    basisLabel: string
    lifecycleLabel: string
    percentLabel: (percent: string) => string
    refreshProgress: string
    progressModes: Record<string, string>
    lifecycleStatuses: Record<string, string>
    workItemsTitle: string
    workItemsLoading: string
    workItemsEmpty: string
    refreshWorkItems: string
    kindTodo: string
    kindTask: string
    upgradeAction: string
    upgradingAction: string
    upgradeSuccess: (title: string) => string
    progressBadge: (percent: string) => string
    priorityLabel: (priority: string) => string
    dueDateLabel: (date: string) => string
    noDueDate: string
    dependenciesLabel: (count: string) => string
    subtasksTitle: (done: string, total: string) => string
    subtaskDone: string
    subtaskPending: string
    priorities: Record<string, string>
  }
  calendarSection: {
    title: string
    loading: string
    defaultOffNotice: string
    exitBehaviorNotice: string
    backgroundEnabledLabel: string
    backgroundEnabledHint: string
    trayResidentLabel: string
    trayResidentHint: string
    autoStartLabel: string
    autoStartHint: string
    missedSummaryLabel: string
    missedSummaryHint: string
    statusOn: string
    statusOff: string
    allBackgroundOffBadge: string
    backgroundActiveBadge: string
    saveAction: string
    savingAction: string
    savedFeedback: string
  }
  reviewSection: {
    title: string
    loading: string
    refresh: string
    emptySession: string
    stageLabel: (stage: string) => string
    submittedSnapshotLabel: (snapshotId: string) => string
    snapshotPinnedNotice: string
    reviewerClosureNotice: string
    commentsTitle: (count: string) => string
    commentsEmpty: string
    anchorRecordLabel: (recordId: string) => string
    linkedTasksLabel: (count: string) => string
    transitionLabel: string
    transitionApply: string
    transitioning: string
    transitionSuccess: (status: string) => string
    statuses: Record<string, string>
  }
  errors: Record<string, string>
  loadFailed: string
  saveFailed: string
  actionFailed: string
}

export const workCopy: Record<WorkLanguage, WorkWords> = {
  zh: {
    title: '模板、工作项与审查中心',
    tablistLabel: '模板与工作管理分区',
    languageToggle: 'EN',
    readonlyBanner: '当前为只读或资料整理模式，不可写入策略、升级任务或提交状态变更。',
    tabs: {
      export: '演示与模板导出',
      tasks: '待办、排期与进度',
      calendar: '日历提醒与后台策略',
      review: '审查整改',
    },
    exportSection: {
      canvasTitle: '演示预演与画布离线导出',
      canvasPrivacyNotice:
        '演示与离线导出默认排除私密与内部内容并脱敏本地路径，HTML 导出无外部网络请求。',
      formatLabel: '导出格式',
      modeLabel: '显示模式',
      outputNameLabel: '输出文件名',
      outputNamePlaceholder: '例如：评审画布.html',
      excludePrivateLabel: '排除私密节点与附件',
      excludeInternalLabel: '排除内部备注与节点',
      stripPathsLabel: '脱敏本机路径与绝对目录',
      exportAction: '执行离线导出',
      exporting: '正在导出…',
      exportResultTitle: '最近导出核验',
      excludedPrivateBadge: (count) => `已排除私密项 ${count} 条`,
      excludedInternalBadge: (count) => `已排除内部项 ${count} 条`,
      pathsStrippedOn: '路径已脱敏',
      pathsStrippedOff: '路径未脱敏',
      outputNameSummary: (name) => `输出文件：${name}`,
      exportSuccess: (name) => `已完成离线导出「${name}」。`,
      invalidOutputNameError: '文件名不能为空，且不能包含路径分隔符或控制字符。',
      formats: {
        html: '离线 HTML',
        svg: '矢量 SVG',
        png: '位图 PNG',
        pdf: '文档 PDF',
        markdown: 'Markdown 大纲',
        native: '织档原生包',
      },
      modes: {
        normal: '普通模式',
        focus: '专注模式',
        reading: '阅读模式',
        presentation: '演示模式',
      },
      templateTitle: '模板提取与去敏检查',
      templateSanitizeNotice:
        '提取的模板仅保留目录结构与规则，不含真实原件文件与敏感字段值。',
      templateKindLabel: '模板类型',
      templateNameLabel: '模板名称',
      templateNamePlaceholder: '例如：建筑方案标准模板',
      stripRealFilesLabel: '剥离真实文件（仅保留结构占位）',
      stripSensitiveFieldsLabel: '剥离敏感字段与个人联系方式',
      extractAction: '提取去敏模板',
      extracting: '正在提取…',
      templateResultTitle: '模板去敏结果',
      realFilesStrippedOn: '不含真实文件',
      realFilesStrippedOff: '含真实文件引用',
      sensitiveStrippedOn: '不含敏感字段值',
      sensitiveStrippedOff: '保留敏感字段',
      directoriesTitle: (count) => `标准目录结构（${count} 项）`,
      directoriesEmpty: '暂无目录项。',
      templateSuccess: (name) => `已提取去敏模板「${name}」。`,
      invalidTemplateNameError: '请输入有效的模板名称。',
      templateKinds: {
        project: '项目模板',
        canvas: '画布模板',
        directory: '目录模板',
      },
    },
    tasksSection: {
      progressTitle: '项目进度与计算依据',
      progressLoading: '正在读取项目进度…',
      progressDefaultNotice:
        '手动设定为默认模式；四种自动计算模式仅更新进度百分比，绝不改变项目生命周期状态。',
      modeLabel: '进度计算模式',
      basisLabel: '当前计算依据',
      lifecycleLabel: '生命周期状态',
      percentLabel: (percent) => `当前进度 ${percent}%`,
      refreshProgress: '刷新进度',
      progressModes: {
        manual: '手动设定（默认）',
        taskCompletion: '按任务完成数',
        weightedTasks: '按任务权重',
        subprojectAverage: '按子项目均值',
        milestone: '按里程碑完成',
      },
      lifecycleStatuses: {
        notStarted: '未开始',
        inProgress: '进行中',
        onHold: '已暂停',
        completed: '已完成',
        archived: '已归档',
      },
      workItemsTitle: '待办升级与排期任务',
      workItemsLoading: '正在读取待办与任务…',
      workItemsEmpty: '当前暂无待办或任务项。',
      refreshWorkItems: '刷新清单',
      kindTodo: '待办',
      kindTask: '任务',
      upgradeAction: '升级为任务',
      upgradingAction: '正在升级…',
      upgradeSuccess: (title) => `已将「${title}」升级为可排期任务。`,
      progressBadge: (percent) => `进度 ${percent}%`,
      priorityLabel: (priority) => `优先级：${priority}`,
      dueDateLabel: (date) => `截止日：${date}`,
      noDueDate: '未设截止日',
      dependenciesLabel: (count) => `前置依赖 ${count} 项`,
      subtasksTitle: (done, total) => `子项（${done}/${total}）`,
      subtaskDone: '已完成',
      subtaskPending: '待完成',
      priorities: {
        low: '低',
        medium: '中',
        high: '高',
        urgent: '紧急',
      },
    },
    calendarSection: {
      title: '本地日历提醒与后台运行策略',
      loading: '正在读取日历与后台策略…',
      defaultOffNotice:
        '后台执行、托盘驻留与开机自启默认全部关闭；启动时汇总错过提醒默认开启。',
      exitBehaviorNotice:
        '关闭窗口与完全退出明确区分；后台能力关闭时，完全退出应用后无残留任务。',
      backgroundEnabledLabel: '后台执行与定时提醒',
      backgroundEnabledHint: '默认关闭。开启后才允许在窗口关闭期间继续执行提醒与本地监听。',
      trayResidentLabel: '托盘 / 菜单栏驻留',
      trayResidentHint: '默认关闭。关闭窗口时默认不常驻系统托盘。',
      autoStartLabel: '开机自动启动',
      autoStartHint: '默认关闭。须由用户主动开启系统登录自启。',
      missedSummaryLabel: '启动时汇总错过提醒',
      missedSummaryHint: '默认开启。应用关闭期间错过的截止与审查提醒，在下次启动时集中呈现。',
      statusOn: '已开启',
      statusOff: '已关闭',
      allBackgroundOffBadge: '后台能力默认全关',
      backgroundActiveBadge: '已启用部分后台能力',
      saveAction: '保存日历与后台策略',
      savingAction: '正在保存…',
      savedFeedback: '日历与后台策略已保存。',
    },
    reviewSection: {
      title: '审查场次与意见整改',
      loading: '正在读取审查场次…',
      refresh: '刷新审查',
      emptySession: '当前暂无进行中的审查场次。',
      stageLabel: (stage) => `阶段：${stage}`,
      submittedSnapshotLabel: (snapshotId) => `固定送审版本：${snapshotId}`,
      snapshotPinnedNotice:
        '审查依据已绑定至固定送审版本快照，后续更换项目定稿不会改变本次送审依据。',
      reviewerClosureNotice:
        '完成关联任务不代评审人结案，所有退回或已整改意见须由评审人复审确认后方可结案。',
      commentsTitle: (count) => `审查意见（${count} 条）`,
      commentsEmpty: '该场次暂无审查意见。',
      anchorRecordLabel: (recordId) => `定位锚点：${recordId}`,
      linkedTasksLabel: (count) => `关联任务 ${count} 个`,
      transitionLabel: '状态流转',
      transitionApply: '更新状态',
      transitioning: '正在更新…',
      transitionSuccess: (status) => `意见状态已更新为「${status}」。`,
      statuses: {
        open: '待处理',
        inProgress: '整改中',
        resolved: '待复审',
        returned: '退回复改',
        closed: '评审人已结案',
      },
    },
    errors: {
      UNSUPPORTED_VERSION: '宿主协议版本不匹配，请更新桌面端后再试。',
      SESSION_EXPIRED: '当前会话已过期，请重新打开工作区。',
      READ_ONLY: '当前处于只读模式，禁止执行写入操作。',
      INVALID_OUTPUT_NAME: '输出文件名不合法。',
      INVALID_TEMPLATE_NAME: '模板名称不合法。',
      INVALID_WORK_ITEM_ID: '工作项标识无效。',
      INVALID_REVIEW_ID: '审查场次标识无效。',
      INVALID_COMMENT_ID: '审查意见标识无效。',
      INVALID_COMMENT_STATUS: '目标审查状态无效。',
      DEPENDENCY_CYCLE: '检测到任务前置依赖环，已拒绝保存。',
    },
    loadFailed: '读取数据失败，请稍后重试。',
    saveFailed: '保存设置失败，输入内容已保留。',
    actionFailed: '操作未完成，请检查状态后重试。',
  },
  en: {
    title: 'Templates, Work Items & Review Hub',
    tablistLabel: 'Templates and work management sections',
    languageToggle: '中文',
    readonlyBanner:
      'Read-only or organize-only mode is active. Policy changes, task upgrades, and review transitions are disabled.',
    tabs: {
      export: 'Presentation & Templates',
      tasks: 'Todos, Schedule & Progress',
      calendar: 'Calendar & Background Policy',
      review: 'Review & Remediation',
    },
    exportSection: {
      canvasTitle: 'Presentation & Offline Canvas Export',
      canvasPrivacyNotice:
        'Presentation and offline exports exclude private and internal items and strip local paths by default. HTML exports make no external network requests.',
      formatLabel: 'Export format',
      modeLabel: 'Display mode',
      outputNameLabel: 'Output file name',
      outputNamePlaceholder: 'e.g. review-canvas.html',
      excludePrivateLabel: 'Exclude private nodes and attachments',
      excludeInternalLabel: 'Exclude internal notes and nodes',
      stripPathsLabel: 'Strip local paths and absolute directories',
      exportAction: 'Run offline export',
      exporting: 'Exporting…',
      exportResultTitle: 'Latest export verification',
      excludedPrivateBadge: (count) => `Excluded ${count} private`,
      excludedInternalBadge: (count) => `Excluded ${count} internal`,
      pathsStrippedOn: 'Paths stripped',
      pathsStrippedOff: 'Paths kept',
      outputNameSummary: (name) => `Output file: ${name}`,
      exportSuccess: (name) => `Offline export completed: "${name}".`,
      invalidOutputNameError:
        'Output file name cannot be empty or contain path separators or control characters.',
      formats: {
        html: 'Offline HTML',
        svg: 'Vector SVG',
        png: 'Raster PNG',
        pdf: 'Document PDF',
        markdown: 'Markdown outline',
        native: 'FolderWeave native package',
      },
      modes: {
        normal: 'Normal',
        focus: 'Focus',
        reading: 'Reading',
        presentation: 'Presentation',
      },
      templateTitle: 'Template Extraction & Sanitization',
      templateSanitizeNotice:
        'Extracted templates preserve directory structure and rules only, with real files and sensitive field values stripped.',
      templateKindLabel: 'Template type',
      templateNameLabel: 'Template name',
      templateNamePlaceholder: 'e.g. Standard Architecture Template',
      stripRealFilesLabel: 'Strip real files (keep structure placeholders only)',
      stripSensitiveFieldsLabel: 'Strip sensitive fields and personal contacts',
      extractAction: 'Extract sanitized template',
      extracting: 'Extracting…',
      templateResultTitle: 'Template sanitization result',
      realFilesStrippedOn: 'No real files included',
      realFilesStrippedOff: 'Includes real file references',
      sensitiveStrippedOn: 'No sensitive values included',
      sensitiveStrippedOff: 'Sensitive values kept',
      directoriesTitle: (count) => `Directory structure (${count})`,
      directoriesEmpty: 'No directories extracted yet.',
      templateSuccess: (name) => `Sanitized template extracted: "${name}".`,
      invalidTemplateNameError: 'Please enter a valid template name.',
      templateKinds: {
        project: 'Project template',
        canvas: 'Canvas template',
        directory: 'Directory template',
      },
    },
    tasksSection: {
      progressTitle: 'Project Progress & Calculation Basis',
      progressLoading: 'Loading project progress…',
      progressDefaultNotice:
        'Manual mode is the default. Automatic calculations update progress percentage only and never alter project lifecycle status.',
      modeLabel: 'Progress mode',
      basisLabel: 'Calculation basis',
      lifecycleLabel: 'Lifecycle status',
      percentLabel: (percent) => `Progress ${percent}%`,
      refreshProgress: 'Refresh progress',
      progressModes: {
        manual: 'Manual (default)',
        taskCompletion: 'Task completion count',
        weightedTasks: 'Weighted tasks',
        subprojectAverage: 'Subproject average',
        milestone: 'Milestone completion',
      },
      lifecycleStatuses: {
        notStarted: 'Not started',
        inProgress: 'In progress',
        onHold: 'On hold',
        completed: 'Completed',
        archived: 'Archived',
      },
      workItemsTitle: 'Todo Upgrade & Scheduled Tasks',
      workItemsLoading: 'Loading todos and tasks…',
      workItemsEmpty: 'No todos or tasks found.',
      refreshWorkItems: 'Refresh list',
      kindTodo: 'Todo',
      kindTask: 'Task',
      upgradeAction: 'Upgrade to task',
      upgradingAction: 'Upgrading…',
      upgradeSuccess: (title) => `Upgraded "${title}" to a scheduled task.`,
      progressBadge: (percent) => `Progress ${percent}%`,
      priorityLabel: (priority) => `Priority: ${priority}`,
      dueDateLabel: (date) => `Due: ${date}`,
      noDueDate: 'No due date',
      dependenciesLabel: (count) => `${count} dependencies`,
      subtasksTitle: (done, total) => `Subtasks (${done}/${total})`,
      subtaskDone: 'Done',
      subtaskPending: 'Pending',
      priorities: {
        low: 'Low',
        medium: 'Medium',
        high: 'High',
        urgent: 'Urgent',
      },
    },
    calendarSection: {
      title: 'Local Calendar Reminders & Background Policy',
      loading: 'Loading calendar and background policy…',
      defaultOffNotice:
        'Background execution, tray residency, and launch at startup are all OFF by default. Missed reminder summary on launch is ON by default.',
      exitBehaviorNotice:
        'Closing the window is distinct from quitting completely. With background features off, quitting leaves no residual tasks.',
      backgroundEnabledLabel: 'Background execution & scheduled reminders',
      backgroundEnabledHint:
        'Off by default. Only runs reminders and local listeners while closed when explicitly enabled.',
      trayResidentLabel: 'Tray / menu bar residency',
      trayResidentHint: 'Off by default. Closing the window does not stay resident in the tray.',
      autoStartLabel: 'Launch at system startup',
      autoStartHint: 'Off by default. Requires explicit user opt-in.',
      missedSummaryLabel: 'Summarize missed reminders on launch',
      missedSummaryHint:
        'On by default. Collects deadline and review reminders missed while the app was closed.',
      statusOn: 'Enabled',
      statusOff: 'Disabled',
      allBackgroundOffBadge: 'Background features all OFF',
      backgroundActiveBadge: 'Some background features enabled',
      saveAction: 'Save calendar & background policy',
      savingAction: 'Saving…',
      savedFeedback: 'Calendar and background policy saved.',
    },
    reviewSection: {
      title: 'Review Session & Remediation',
      loading: 'Loading review session…',
      refresh: 'Refresh review',
      emptySession: 'No active review session.',
      stageLabel: (stage) => `Stage: ${stage}`,
      submittedSnapshotLabel: (snapshotId) => `Pinned submitted snapshot: ${snapshotId}`,
      snapshotPinnedNotice:
        'Review evidence is pinned to the submitted snapshot. Changing the project final later does not alter the submitted basis.',
      reviewerClosureNotice:
        'Completing linked tasks does not close a review comment on behalf of the reviewer. Reviewer sign-off is required.',
      commentsTitle: (count) => `Review comments (${count})`,
      commentsEmpty: 'No review comments in this session.',
      anchorRecordLabel: (recordId) => `Anchor record: ${recordId}`,
      linkedTasksLabel: (count) => `${count} linked tasks`,
      transitionLabel: 'Status transition',
      transitionApply: 'Apply status',
      transitioning: 'Updating…',
      transitionSuccess: (status) => `Comment status updated to "${status}".`,
      statuses: {
        open: 'Open',
        inProgress: 'In remediation',
        resolved: 'Ready for re-review',
        returned: 'Returned for revision',
        closed: 'Closed by reviewer',
      },
    },
    errors: {
      UNSUPPORTED_VERSION: 'Host protocol version mismatch. Please update the desktop app.',
      SESSION_EXPIRED: 'Session expired. Please reopen the workspace.',
      READ_ONLY: 'Workspace is read-only; write actions are disabled.',
      INVALID_OUTPUT_NAME: 'Output file name is invalid.',
      INVALID_TEMPLATE_NAME: 'Template name is invalid.',
      INVALID_WORK_ITEM_ID: 'Work item ID is invalid.',
      INVALID_REVIEW_ID: 'Review session ID is invalid.',
      INVALID_COMMENT_ID: 'Review comment ID is invalid.',
      INVALID_COMMENT_STATUS: 'Target review status is invalid.',
      DEPENDENCY_CYCLE: 'Dependency cycle detected and rejected.',
    },
    loadFailed: 'Failed to load data. Please try again.',
    saveFailed: 'Failed to save settings. Your input has been preserved.',
    actionFailed: 'Action failed. Please check the current state and try again.',
  },
}
