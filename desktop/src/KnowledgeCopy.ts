export type KnowledgeLanguage = 'zh' | 'en'

export type KnowledgeWords = {
  title: string
  tablistLabel: string
  languageToggle: string
  readonlyBanner: string
  tabs: {
    library: string
    pages: string
    external: string
  }
  librarySection: {
    listTitle: string
    loading: string
    empty: string
    refresh: string
    filterValidityLabel: string
    filterAll: string
    storageSafetyNotice: string
    validityRuleNotice: string
    removeSafetyNotice: string
    registerTitle: string
    scopeLabel: string
    titleLabel: string
    titlePlaceholder: string
    categoryLabel: string
    storageModeLabel: string
    standardCodeLabel: string
    standardCodePlaceholder: string
    validityLabel: string
    registerAction: string
    registering: string
    registerSuccess: (title: string) => string
    invalidTitleError: string
    standardCodeDisplay: (code: string) => string
    noStandardCode: string
    affectedProjectsLabel: (count: string) => string
    supersededByLabel: (id: string) => string
    removeAction: string
    removeConfirmText: (title: string, isManaged: boolean) => string
    removeConfirmAction: string
    removeCancelAction: string
    removeSuccess: (title: string) => string
    scopes: Record<string, string>
    categories: Record<string, string>
    storageModes: Record<string, string>
    validities: Record<string, string>
  }
  pagesSection: {
    title: string
    loading: string
    empty: string
    refresh: string
    autoSaveOnBadge: string
    autoSaveOffBadge: string
    autoBackupOffBadge: string
    autoBackupOnBadge: string
    savePolicyNotice: string
    blocksTitle: (count: string) => string
    blocksEmpty: string
    linksTitle: string
    outgoingLinksTitle: (count: string) => string
    outgoingLinksEmpty: string
    backlinksLabel: (count: string) => string
    historyCountLabel: (count: string) => string
    restoreTitle: string
    restoreBackupNotice: string
    versionIdLabel: string
    versionIdPlaceholder: string
    restoreAction: string
    restoringAction: string
    restoreSuccess: (title: string, count: string) => string
    blockTypes: Record<string, string>
    scopes: Record<string, string>
  }
  externalSection: {
    markdownTitle: string
    loading: string
    refresh: string
    defaultReadOnlyBadge: string
    editEnabledBadge: string
    editDisabledBadge: string
    readOnlyPolicyNotice: string
    protectedDirsTitle: string
    protectedDirsEmpty: string
    conflictAlert: string
    noConflictBadge: string
    enableEditAction: string
    disableEditAction: string
    togglingEdit: string
    editEnabledFeedback: string
    editDisabledFeedback: string
    exportTitle: string
    exportPolicyNotice: string
    formatLabel: string
    includeAttachmentsLabel: string
    rewriteLinksLabel: string
    excludePrivateLabel: string
    exportAction: string
    exportingAction: string
    exportResultTitle: string
    pageCountMetric: string
    attachmentCountMetric: string
    relativeLinksLabel: string
    relativeLinksRewrittenYes: string
    relativeLinksRewrittenNo: string
    lossyTitle: (count: string) => string
    lossyEmpty: string
    exportSuccess: (pages: string, attachments: string) => string
    formats: Record<string, string>
  }
  errors: Record<string, string>
  loadFailed: string
  actionFailed: string
}

export const knowledgeCopy: Record<KnowledgeLanguage, KnowledgeWords> = {
  zh: {
    title: '资料库与知识库',
    tablistLabel: '资料库与知识库分区',
    languageToggle: 'EN',
    readonlyBanner: '当前处于只读或资料整理模式，禁止登记资料、恢复版本、开启外部写入或导出。',
    tabs: {
      library: '资料库与规范有效性',
      pages: '块编辑知识页与双链历史',
      external: '外部 Markdown 与整库导出',
    },
    librarySection: {
      listTitle: '资料条目与规范效力清单',
      loading: '正在读取资料库条目…',
      empty: '当前暂无资料条目。',
      refresh: '刷新资料库',
      filterValidityLabel: '按效力筛选',
      filterAll: '全部效力状态',
      storageSafetyNotice:
        '默认以引用方式登记外部资料；托管副本与外部来源分开管理，修改来源不会覆盖托管副本。',
      validityRuleNotice:
        '规范效力须人工维护或由本地记录导入，不凭文件名自动认定有效，禁止循环替代。',
      removeSafetyNotice:
        '移除资料条目仅删除织档记录，绝不删除或移动外部原件；托管副本须在独立入口确认清理。',
      registerTitle: '登记新资料条目',
      scopeLabel: '归属作用域',
      titleLabel: '资料标题',
      titlePlaceholder: '例如：建筑设计防火规范',
      categoryLabel: '资料类型',
      storageModeLabel: '保存方式',
      standardCodeLabel: '规范编号',
      standardCodePlaceholder: '例如：GB 50016-2014（可选）',
      validityLabel: '效力状态',
      registerAction: '登记资料条目',
      registering: '正在登记…',
      registerSuccess: (title) => `已登记资料条目「${title}」。`,
      invalidTitleError: '资料标题不能为空，且不能包含控制字符。',
      standardCodeDisplay: (code) => `编号：${code}`,
      noStandardCode: '未填写编号',
      affectedProjectsLabel: (count) => `受影响项目 ${count} 个`,
      supersededByLabel: (id) => `已被替代：${id}`,
      removeAction: '移除条目',
      removeConfirmText: (title, isManaged) =>
        isManaged
          ? `确认仅从资料库移除「${title}」记录？此操作不会删除外部原件，也不会自动清理托管副本文件。`
          : `确认仅从资料库移除「${title}」记录？此操作不会删除或移动磁盘上的外部原件。`,
      removeConfirmAction: '确认仅移除记录',
      removeCancelAction: '取消',
      removeSuccess: (title) => `已移除「${title}」条目记录，外部原件未被删除。`,
      scopes: {
        space: '空间资料库',
        project: '项目资料库',
      },
      categories: {
        standard: '规范标准',
        regulation: '法律法规',
        contractTemplate: '合同范本',
        product: '产品资料',
        technology: '技术文档',
        designAsset: '设计素材',
        paper: '研究论文',
        finance: '财务资料',
        workTemplate: '工作模板',
        case: '参考案例',
      },
      storageModes: {
        referenced: '引用原件',
        managed: '托管副本',
      },
      validities: {
        active: '现行',
        repealed: '废止',
        superseded: '被替代',
        upcoming: '待实施',
        unverified: '待核实',
      },
    },
    pagesSection: {
      title: '块编辑知识页与双链历史',
      loading: '正在读取知识页…',
      empty: '当前暂无知识页。',
      refresh: '刷新知识页',
      autoSaveOnBadge: '当前编辑自动保存：已开启',
      autoSaveOffBadge: '当前编辑自动保存：已关闭',
      autoBackupOffBadge: '周期自动备份：默认关闭',
      autoBackupOnBadge: '周期自动备份：已开启',
      savePolicyNotice:
        '当前知识页编辑默认自动保存以防意外丢失；项目周期自动备份默认保持关闭，由用户按需开启。',
      blocksTitle: (count) => `页面块内容（${count} 块）`,
      blocksEmpty: '该页面暂无内容块。',
      linksTitle: '双向链接与反查统计',
      outgoingLinksTitle: (count) => `出链引用（${count} 条）`,
      outgoingLinksEmpty: '暂无双链引用。',
      backlinksLabel: (count) => `反链数 ${count}`,
      historyCountLabel: (count) => `历史版本 ${count} 个`,
      restoreTitle: '历史版本恢复',
      restoreBackupNotice:
        '恢复前自动留底：执行恢复会先为当前内容自动保留快照，再生成新的历史版本，不会覆盖现有记录。',
      versionIdLabel: '目标历史版本（可选）',
      versionIdPlaceholder: '留空恢复最近命名版本，例如：v1-20261220',
      restoreAction: '留底并恢复历史版本',
      restoringAction: '正在留底并恢复…',
      restoreSuccess: (title, count) => `已为「${title}」完成恢复前自动留底，当前历史版本数 ${count}。`,
      blockTypes: {
        heading: '标题块',
        paragraph: '段落块',
        quote: '引用块',
        list: '列表块',
        checklist: '清单块',
        table: '表格块',
        code: '代码块',
        callout: '提示块',
        toggle: '折叠块',
        divider: '分割线',
        media: '媒体块',
        attachment: '附件块',
        formula: '公式块',
      },
      scopes: {
        space: '空间知识库',
        project: '项目知识库',
      },
    },
    externalSection: {
      markdownTitle: '外部 Markdown 目录治理',
      loading: '正在读取外部 Markdown 状态…',
      refresh: '刷新状态',
      defaultReadOnlyBadge: '默认只读',
      editEnabledBadge: '已显式开启编辑',
      editDisabledBadge: '外部写入已锁定（只读）',
      readOnlyPolicyNotice:
        '外部 Markdown 目录默认只读，须显式授权后才允许写入；写入前检查外部变化，绝不改动受保护的第三方配置目录。',
      protectedDirsTitle: '受保护目录（禁止改动）',
      protectedDirsEmpty: '暂无受保护目录记录。',
      conflictAlert:
        '检测到外部修改冲突：目标 Markdown 文件在织档外已被修改，已阻止自动覆盖，请先人工核对差异。',
      noConflictBadge: '未检测到外部冲突',
      enableEditAction: '显式启用外部编辑',
      disableEditAction: '恢复为只读模式',
      togglingEdit: '正在切换授权…',
      editEnabledFeedback: '已显式启用外部 Markdown 编辑，写入前将继续执行冲突检测。',
      editDisabledFeedback: '已将外部 Markdown 目录切回默认只读模式。',
      exportTitle: '整库导出与有损转换清单',
      exportPolicyNotice:
        '导出带附件与目录层级的开放副本并重写相对链接，自动排除私密内容且不改动源知识库；所有降级项均在下方列出。',
      formatLabel: '导出格式',
      includeAttachmentsLabel: '随包导出附件并保留层级',
      rewriteLinksLabel: '重写为可移植相对链接',
      excludePrivateLabel: '自动排除私密页面与内部备注',
      exportAction: '执行整库导出',
      exportingAction: '正在导出整库…',
      exportResultTitle: '整库导出核验结果',
      pageCountMetric: '导出页面数',
      attachmentCountMetric: '导出附件数',
      relativeLinksLabel: '相对链接重写',
      relativeLinksRewrittenYes: '已重写为相对链接',
      relativeLinksRewrittenNo: '保持原始链接',
      lossyTitle: (count) => `有损转换清单（${count} 项）`,
      lossyEmpty: '本次导出无有损转换项。',
      exportSuccess: (pages, attachments) =>
        `已完成整库导出，共 ${pages} 个页面、${attachments} 个附件。`,
      formats: {
        markdownBundle: 'Markdown 整库包（含附件）',
        html: '离线 HTML 文档集',
        pdf: '归档 PDF',
        docx: 'Word（DOCX）',
      },
    },
    errors: {
      UNSUPPORTED_VERSION: '宿主协议版本不匹配，请更新桌面端后再试。',
      SESSION_EXPIRED: '当前会话已过期，请重新打开工作区。',
      READ_ONLY: '当前处于只读模式，禁止执行写入操作。',
      INVALID_LIBRARY_TITLE: '资料标题无效，请检查后重试。',
      INVALID_PAGE_ID: '知识页标识无效。',
      EXTERNAL_CONFLICT: '检测到外部文件冲突，已中止写入以保护原文件。',
      CIRCULAR_SUPERSEDED: '检测到规范循环替代关系，已拒绝保存。',
    },
    loadFailed: '读取知识与资料数据失败，请稍后重试。',
    actionFailed: '操作未完成，请检查状态后重试。',
  },
  en: {
    title: 'Library & Knowledge Hub',
    tablistLabel: 'Library and knowledge sections',
    languageToggle: '中文',
    readonlyBanner:
      'Read-only or organize-only mode is active. Registering items, restoring versions, enabling external writes, and exporting are disabled.',
    tabs: {
      library: 'Library & Standard Validity',
      pages: 'Block Pages, Links & History',
      external: 'External Markdown & Export',
    },
    librarySection: {
      listTitle: 'Library Entries & Standard Validity',
      loading: 'Loading library items…',
      empty: 'No library entries yet.',
      refresh: 'Refresh library',
      filterValidityLabel: 'Filter by validity',
      filterAll: 'All validity states',
      storageSafetyNotice:
        'External materials default to referenced mode. Managed copies stay isolated from external originals so source edits do not overwrite managed copies.',
      validityRuleNotice:
        'Standard validity is maintained manually or imported from local records; filenames never auto-certify validity and circular supersession is blocked.',
      removeSafetyNotice:
        'Removing a library entry deletes only the FolderWeave record and never deletes or moves external originals; managed copies are cleaned up separately.',
      registerTitle: 'Register Library Entry',
      scopeLabel: 'Scope',
      titleLabel: 'Entry title',
      titlePlaceholder: 'e.g. Fire Protection Code for Building Design',
      categoryLabel: 'Category',
      storageModeLabel: 'Storage mode',
      standardCodeLabel: 'Standard code',
      standardCodePlaceholder: 'e.g. GB 50016-2014 (optional)',
      validityLabel: 'Validity status',
      registerAction: 'Register library item',
      registering: 'Registering…',
      registerSuccess: (title) => `Registered library item "${title}".`,
      invalidTitleError: 'Title cannot be empty or contain control characters.',
      standardCodeDisplay: (code) => `Code: ${code}`,
      noStandardCode: 'No standard code',
      affectedProjectsLabel: (count) => `${count} affected projects`,
      supersededByLabel: (id) => `Superseded by: ${id}`,
      removeAction: 'Remove entry',
      removeConfirmText: (title, isManaged) =>
        isManaged
          ? `Remove "${title}" from the library index only? External originals are never deleted, and managed copy files remain intact.`
          : `Remove "${title}" from the library index only? External original files on disk will NOT be deleted or moved.`,
      removeConfirmAction: 'Confirm record removal',
      removeCancelAction: 'Cancel',
      removeSuccess: (title) => `Removed record "${title}". External originals were untouched.`,
      scopes: {
        space: 'Space library',
        project: 'Project library',
      },
      categories: {
        standard: 'Standard',
        regulation: 'Regulation',
        contractTemplate: 'Contract template',
        product: 'Product sheet',
        technology: 'Technical doc',
        designAsset: 'Design asset',
        paper: 'Research paper',
        finance: 'Finance record',
        workTemplate: 'Work template',
        case: 'Case study',
      },
      storageModes: {
        referenced: 'Referenced original',
        managed: 'Managed copy',
      },
      validities: {
        active: 'Active',
        repealed: 'Repealed',
        superseded: 'Superseded',
        upcoming: 'Upcoming',
        unverified: 'Unverified',
      },
    },
    pagesSection: {
      title: 'Block Knowledge Page, Links & History',
      loading: 'Loading knowledge page…',
      empty: 'No knowledge page available.',
      refresh: 'Refresh page',
      autoSaveOnBadge: 'Current edit auto-save: ON',
      autoSaveOffBadge: 'Current edit auto-save: OFF',
      autoBackupOffBadge: 'Periodic auto-backup: OFF by default',
      autoBackupOnBadge: 'Periodic auto-backup: ON',
      savePolicyNotice:
        'Auto-save for active page edits is ON by default to prevent loss; periodic project auto-backup remains OFF by default unless opted in.',
      blocksTitle: (count) => `Page blocks (${count})`,
      blocksEmpty: 'No content blocks in this page.',
      linksTitle: 'Bidirectional Links & Backlinks',
      outgoingLinksTitle: (count) => `Outgoing links (${count})`,
      outgoingLinksEmpty: 'No outgoing wikilinks.',
      backlinksLabel: (count) => `${count} backlinks`,
      historyCountLabel: (count) => `${count} history versions`,
      restoreTitle: 'Restore Version History',
      restoreBackupNotice:
        'Automatic pre-restore backup: restoring first snapshots current content before creating a new history version, without overwriting prior records.',
      versionIdLabel: 'Target version ID (optional)',
      versionIdPlaceholder: 'Leave empty to restore latest named version',
      restoreAction: 'Backup & restore version',
      restoringAction: 'Backing up & restoring…',
      restoreSuccess: (title, count) =>
        `Backed up current content and restored "${title}" (${count} history versions).`,
      blockTypes: {
        heading: 'Heading',
        paragraph: 'Paragraph',
        quote: 'Quote',
        list: 'List',
        checklist: 'Checklist',
        table: 'Table',
        code: 'Code',
        callout: 'Callout',
        toggle: 'Toggle',
        divider: 'Divider',
        media: 'Media',
        attachment: 'Attachment',
        formula: 'Formula',
      },
      scopes: {
        space: 'Space knowledge',
        project: 'Project knowledge',
      },
    },
    externalSection: {
      markdownTitle: 'External Markdown Directory Governance',
      loading: 'Loading external Markdown status…',
      refresh: 'Refresh status',
      defaultReadOnlyBadge: 'Read-only by default',
      editEnabledBadge: 'Explicit editing enabled',
      editDisabledBadge: 'External writes locked (read-only)',
      readOnlyPolicyNotice:
        'External Markdown folders are read-only by default and require explicit opt-in to write. Conflict checks run before writes and protected config directories are never touched.',
      protectedDirsTitle: 'Protected config directories (untouched)',
      protectedDirsEmpty: 'No protected directories listed.',
      conflictAlert:
        'External modification conflict detected: target Markdown files changed outside FolderWeave. Automatic overwrite is blocked until reviewed.',
      noConflictBadge: 'No external conflict detected',
      enableEditAction: 'Explicitly enable external editing',
      disableEditAction: 'Return to read-only mode',
      togglingEdit: 'Updating access…',
      editEnabledFeedback:
        'External Markdown editing is explicitly enabled; conflict detection remains active.',
      editDisabledFeedback: 'External Markdown directory returned to default read-only mode.',
      exportTitle: 'Full Knowledge Export & Lossy Conversions',
      exportPolicyNotice:
        'Exports portable copies with attachments and rewritten relative links while excluding private items and keeping the source knowledge base untouched.',
      formatLabel: 'Export format',
      includeAttachmentsLabel: 'Include attachments and folder hierarchy',
      rewriteLinksLabel: 'Rewrite links as portable relative paths',
      excludePrivateLabel: 'Exclude private pages and internal notes',
      exportAction: 'Export full knowledge bundle',
      exportingAction: 'Exporting bundle…',
      exportResultTitle: 'Bundle export verification',
      pageCountMetric: 'Exported pages',
      attachmentCountMetric: 'Exported attachments',
      relativeLinksLabel: 'Relative link rewrite',
      relativeLinksRewrittenYes: 'Relative links rewritten',
      relativeLinksRewrittenNo: 'Original links kept',
      lossyTitle: (count) => `Lossy conversions (${count})`,
      lossyEmpty: 'No lossy conversions in this export.',
      exportSuccess: (pages, attachments) =>
        `Exported full knowledge bundle (${pages} pages, ${attachments} attachments).`,
      formats: {
        markdownBundle: 'Markdown bundle (with attachments)',
        html: 'Offline HTML bundle',
        pdf: 'Archive PDF',
        docx: 'Word (DOCX)',
      },
    },
    errors: {
      UNSUPPORTED_VERSION: 'Host protocol version mismatch. Please update the desktop app.',
      SESSION_EXPIRED: 'Session expired. Please reopen the workspace.',
      READ_ONLY: 'Workspace is read-only; write actions are disabled.',
      INVALID_LIBRARY_TITLE: 'Library item title is invalid.',
      INVALID_PAGE_ID: 'Knowledge page ID is invalid.',
      EXTERNAL_CONFLICT: 'External file conflict detected; write aborted to protect originals.',
      CIRCULAR_SUPERSEDED: 'Circular supersession detected and rejected.',
    },
    loadFailed: 'Failed to load library and knowledge data. Please try again.',
    actionFailed: 'Action failed. Please check the current state and try again.',
  },
}
