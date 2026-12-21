import type {
  AnnotationKind,
  CadSpace,
  DiffKind,
  DocumentViewMode,
} from './bridge/proPreview'

export type ProPreviewLanguage = 'zh' | 'en'

export type ProPreviewWords = {
  title: string
  tablistLabel: string
  languageToggle: string
  readonlyBanner: string
  tabs: {
    reader: string
    annotations: string
    ocr: string
    compare: string
  }
  reader: {
    docTitle: string
    formatLabel: string
    viewModeGroupLabel: string
    viewModes: Record<DocumentViewMode, string>
    pageCount: (count: string) => string
    encryptedBadge: string
    encryptedNotice: string
    sealWarningDefault: string
    bookmarksTitle: string
    bookmarksEmpty: string
    bookmarkPage: (page: string) => string
    pagesTitle: string
    pageLabel: (page: string) => string
    pageDimensions: (width: string, height: string) => string
    scannedEmptyPage: string
    refreshDocument: string
    cadTitle: string
    cadSpaceGroupLabel: string
    cadSpaces: Record<CadSpace, string>
    cadEntityCount: (visible: string, total: string) => string
    cadLayersTitle: string
    cadLayerEntities: (count: string) => string
    cadLayersEmpty: string
    cadMeasureTitle: string
    cadDistanceLabel: string
    cadAreaLabel: string
    cadScaleNotice: string
    albumTitle: string
    albumTotal: (count: string) => string
    albumShowGpsLabel: string
    albumGpsHiddenNotice: string
    albumGpsVisibleNotice: string
    albumGroupsEmpty: string
    albumGroupCount: (count: string) => string
  }
  annotations: {
    title: string
    nonIntrusiveNotice: string
    listTitle: string
    empty: string
    needsReviewBadge: string
    needsReviewNotice: string
    preservedExcerptLabel: string
    sourceFingerprint: (sha: string) => string
    jumpAction: string
    jumpFeedback: (anchor: string) => string
    jumpNeedsReviewFeedback: (anchor: string) => string
    kinds: Record<string, string>
    formTitle: string
    kindLabel: string
    anchorTypeLabel: string
    anchorTypes: Record<string, string>
    pageOrLineLabel: string
    layerOrSheetLabel: string
    textLabel: string
    textPlaceholder: string
    excerptLabel: string
    excerptPlaceholder: string
    submitAction: string
    submitting: string
    textRequiredError: string
    savedFeedback: string
  }
  ocr: {
    title: string
    authNotice: string
    defaultOffHint: string
    statusRunning: string
    statusPaused: string
    statusDisabled: string
    indexedCount: (count: string) => string
    pauseAction: string
    resumeAction: string
    refreshAction: string
    saving: string
    savedFeedback: string
    switches: {
      ocrEnabled: { label: string; hint: string }
      officeFullTextEnabled: { label: string; hint: string }
      archiveIndexEnabled: { label: string; hint: string }
      snapshotIndexEnabled: { label: string; hint: string }
    }
  }
  compare: {
    diffTitle: string
    leftRecordLabel: string
    rightRecordLabel: string
    kindLabel: string
    kinds: Record<string, string>
    runDiffAction: string
    runningDiff: string
    sameBadge: string
    differentBadge: string
    addedLinesLabel: string
    removedLinesLabel: string
    changedLinesLabel: string
    fallbackNote: string
    diffTargetError: string
    convertTitle: string
    noOverwriteNotice: string
    fidelityWarning: string
    sourceFormatLabel: string
    targetFormatLabel: string
    outputNameLabel: string
    outputNamePlaceholder: string
    includeAnnotationsLabel: string
    convertAction: string
    converting: string
    outputEmptyError: string
    outputInvalidError: string
    outputSameNameError: string
    convertSuccess: (outputName: string, bytes: string) => string
  }
  errors: Record<string, string>
  loadFailed: string
  saveFailed: string
  actionFailed: string
}

export const proPreviewCopy: Record<ProPreviewLanguage, ProPreviewWords> = {
  zh: {
    title: '专业预览与离线处理工作台',
    tablistLabel: '专业预览工作台分区',
    languageToggle: 'EN',
    readonlyBanner: '当前为只读或资料整理模式，禁止写入批注、索引配置或转换副本。',
    tabs: {
      reader: '文档与图纸阅读',
      annotations: '非侵入批注与回跳',
      ocr: '离线 OCR 与索引',
      compare: '文件对比与离线转换',
    },
    reader: {
      docTitle: '文档阅读（PDF / OFD）',
      formatLabel: '格式',
      viewModeGroupLabel: '页面阅读模式',
      viewModes: {
        single: '单页',
        double: '双页',
        continuous: '连续',
      },
      pageCount: count => `共 ${count} 页`,
      encryptedBadge: '已加密',
      encryptedNotice: '文档已加密，需提供有效密码后方可离线解密阅读。',
      sealWarningDefault: '印章显示不代表电子签名验证',
      bookmarksTitle: '目录书签',
      bookmarksEmpty: '当前文档无目录书签。',
      bookmarkPage: page => `第 ${page} 页`,
      pagesTitle: '页面预览',
      pageLabel: page => `第 ${page} 页`,
      pageDimensions: (width, height) => `${width} × ${height} pt`,
      scannedEmptyPage: '本页无可选文字层（可能为扫描件）。',
      refreshDocument: '刷新预览',
      cadTitle: '二维 CAD 图纸检查与测量',
      cadSpaceGroupLabel: '图纸空间切换',
      cadSpaces: {
        model: '模型空间',
        layout: '布局空间',
      },
      cadEntityCount: (visible, total) => `可见图元 ${visible} / 共 ${total}`,
      cadLayersTitle: '图层显隐控制',
      cadLayerEntities: count => `${count} 个图元`,
      cadLayersEmpty: '当前图纸无图层信息。',
      cadMeasureTitle: '真实坐标测量',
      cadDistanceLabel: '测量距离',
      cadAreaLabel: '测量面积',
      cadScaleNotice: '平移与缩放后保持图纸真实坐标量值，未知单位不误报精度。',
      albumTitle: '图片相册与 GPS 隐私',
      albumTotal: count => `共 ${count} 张图片`,
      albumShowGpsLabel: '显示拍摄 GPS 位置信息',
      albumGpsHiddenNotice: 'GPS 显示默认关闭，坐标信息已隐藏且不会外发。',
      albumGpsVisibleNotice: '已显式开启当前视图的 GPS 显示，导出或交付仍受隐私预检拦截。',
      albumGroupsEmpty: '当前目录暂无图片分组。',
      albumGroupCount: count => `${count} 张`,
    },
    annotations: {
      title: '非侵入批注与跨格式回跳',
      nonIntrusiveNotice: '批注与截取仅保存在管理数据中，原件字节保持不变。',
      listTitle: '已保存批注',
      empty: '当前文件暂无批注记录。',
      needsReviewBadge: '内容已变，需复核',
      needsReviewNotice: '原文件内容已变化，已保留原始截取供复核，不会自动指向新内容。',
      preservedExcerptLabel: '保留原截取',
      sourceFingerprint: sha => `来源指纹 ${sha.slice(0, 12)}`,
      jumpAction: '回跳定位',
      jumpFeedback: anchor => `已定位至 ${anchor}`,
      jumpNeedsReviewFeedback: anchor => `来源已变，仅展示原锚点位置（${anchor}）供复核`,
      kinds: {
        highlight: '高亮',
        note: '批注',
        excerpt: '来源截取',
        callout: '标注框',
        stamp: '审查标记',
      },
      formTitle: '新增批注',
      kindLabel: '批注类型',
      anchorTypeLabel: '跨格式定位类型',
      anchorTypes: {
        pdfPageRect: 'PDF 页面区域',
        ofdPageRect: 'OFD 页面区域',
        sheetCell: '工作簿单元格',
        slideRegion: '幻灯片区域',
        cadPoint: 'CAD 图层坐标',
        imageRect: '图片区域',
        mediaRange: '影音时间段',
        codeLine: '代码行号',
        heading: '文档标题',
      },
      pageOrLineLabel: '页码 / 行号 / 坐标',
      layerOrSheetLabel: '图层 / 工作表 / 标识',
      textLabel: '批注内容',
      textPlaceholder: '输入核对结论或修改意见',
      excerptLabel: '来源截取文本（可选）',
      excerptPlaceholder: '保留原件摘录，原件改动后仍可对照复核',
      submitAction: '保存批注',
      submitting: '正在保存…',
      textRequiredError: '请输入批注内容。',
      savedFeedback: '批注已保存到管理数据，原件未修改。',
    },
    ocr: {
      title: '离线 OCR 与专业正文索引',
      authNotice: '全部识别与正文索引默认关闭，仅在本地离线运行；关闭后撤权，不主动扫盘。',
      defaultOffHint: '四项索引开关默认全关，按需逐项显式授权开启。',
      statusRunning: '运行中',
      statusPaused: '已暂停',
      statusDisabled: '未开启',
      indexedCount: count => `已索引文档 ${count} 份`,
      pauseAction: '暂停索引',
      resumeAction: '继续索引',
      refreshAction: '刷新状态',
      saving: '正在更新授权设置…',
      savedFeedback: '离线索引授权设置已更新。',
      switches: {
        ocrEnabled: {
          label: '离线 OCR 识别',
          hint: '仅对授权目录中的图片与扫描 PDF 执行本地离线文字识别。',
        },
        officeFullTextEnabled: {
          label: '办公与文档正文索引',
          hint: '在本地建立 Word / 表格 / 幻灯片 / 批注正文全文索引。',
        },
        archiveIndexEnabled: {
          label: '压缩包内容索引',
          hint: '只读索引压缩包内目录与允许读取的文本清单。',
        },
        snapshotIndexEnabled: {
          label: '历史快照正文索引',
          hint: '允许在授权范围内检索历史快照正文并定位原版。',
        },
      },
    },
    compare: {
      diffTitle: '文件对比（文字 / 表格 / 视觉）',
      leftRecordLabel: '基准文件标识',
      rightRecordLabel: '对比文件标识',
      kindLabel: '对比方式',
      kinds: {
        text: '文本与代码行',
        table: '工作簿表格',
        visual: '图纸与视觉版本',
        metadata: '元数据与指纹回退',
      },
      runDiffAction: '开始对比',
      runningDiff: '正在对比…',
      sameBadge: '内容一致',
      differentBadge: '存在差异',
      addedLinesLabel: '新增行',
      removedLinesLabel: '删除行',
      changedLinesLabel: '变更行',
      fallbackNote: '非结构化或受限格式自动回退至元数据与哈希指纹对比，并标明未比较范围。',
      diffTargetError: '请同时提供基准文件与对比文件标识。',
      convertTitle: '离线转换并另存为新文件',
      noOverwriteNotice: '转换结果仅另存为新文件，绝不覆盖原件，原件摘要保持不变。',
      fidelityWarning: '离线导出副本不保留电子签名验证效力，复杂版式、图层或印章可能存在有损差异。',
      sourceFormatLabel: '源格式',
      targetFormatLabel: '目标格式',
      outputNameLabel: '另存新文件名',
      outputNamePlaceholder: '例如：设计说明.html',
      includeAnnotationsLabel: '导出带批注副本',
      convertAction: '离线另存为新文件',
      converting: '正在离线转换…',
      outputEmptyError: '请输入另存新文件名。',
      outputInvalidError: '文件名不能包含路径分隔符、控制字符或相对路径。',
      outputSameNameError: '新文件名不能与原件同名，请另存为新文件。',
      convertSuccess: (outputName, bytes) => `已离线另存为 ${outputName}（${bytes}），原件保持不变。`,
    },
    errors: {
      UNSUPPORTED_VERSION: '宿主协议版本不兼容，请升级应用后重试。',
      SESSION_EXPIRED: '工作会话已失效，请重新打开项目。',
      INVALID_RECORD_ID: '文件标识无效。',
      INVALID_ANNOTATION_TEXT: '批注内容无效或包含非法控制字符。',
      INVALID_COMPARE_TARGET: '对比文件标识无效。',
      INVALID_OUTPUT_NAME: '输出文件名无效，请避免路径分隔符或非法字符。',
      CONFLICT: '目标文件名已存在，拒绝覆盖原件。',
      READ_ONLY: '当前模式不允许写入操作。',
    },
    loadFailed: '读取专业预览数据失败，请重试。',
    saveFailed: '保存失败，当前输入已保留。',
    actionFailed: '操作未完成，请稍后重试。',
  },
  en: {
    title: 'Pro Preview & Offline Processing Studio',
    tablistLabel: 'Pro preview studio sections',
    languageToggle: '中文',
    readonlyBanner: 'Read-only or organize-only mode: annotations, index settings, and conversions are locked.',
    tabs: {
      reader: 'Documents & CAD',
      annotations: 'Annotations & Jump-back',
      ocr: 'Offline OCR & Indexing',
      compare: 'Diff & Offline Convert',
    },
    reader: {
      docTitle: 'Document Reader (PDF / OFD)',
      formatLabel: 'Format',
      viewModeGroupLabel: 'Document view mode',
      viewModes: {
        single: 'Single page',
        double: 'Two-page',
        continuous: 'Continuous',
      },
      pageCount: count => `${count} pages`,
      encryptedBadge: 'Encrypted',
      encryptedNotice: 'This document is encrypted and requires a valid password to decrypt locally.',
      sealWarningDefault: 'Seal rendering does not verify electronic signatures',
      bookmarksTitle: 'Bookmarks',
      bookmarksEmpty: 'No bookmarks found in this document.',
      bookmarkPage: page => `Page ${page}`,
      pagesTitle: 'Page preview',
      pageLabel: page => `Page ${page}`,
      pageDimensions: (width, height) => `${width} × ${height} pt`,
      scannedEmptyPage: 'No selectable text layer on this page (likely scanned).',
      refreshDocument: 'Refresh preview',
      cadTitle: '2D CAD Inspection & Measurement',
      cadSpaceGroupLabel: 'CAD space switcher',
      cadSpaces: {
        model: 'Model space',
        layout: 'Layout space',
      },
      cadEntityCount: (visible, total) => `${visible} / ${total} visible entities`,
      cadLayersTitle: 'Layer visibility',
      cadLayerEntities: count => `${count} entities`,
      cadLayersEmpty: 'No layers found in this drawing.',
      cadMeasureTitle: 'True-coordinate measurements',
      cadDistanceLabel: 'Distance',
      cadAreaLabel: 'Area',
      cadScaleNotice: 'Measurements remain true to drawing coordinates across pan and zoom.',
      albumTitle: 'Photo Album & GPS Privacy',
      albumTotal: count => `${count} images`,
      albumShowGpsLabel: 'Show photo GPS coordinates',
      albumGpsHiddenNotice: 'GPS display is OFF by default; location coordinates remain hidden and are never sent.',
      albumGpsVisibleNotice: 'GPS display is enabled for this view; exports remain protected by output privacy checks.',
      albumGroupsEmpty: 'No dated image groups available.',
      albumGroupCount: count => `${count} items`,
    },
    annotations: {
      title: 'Non-intrusive Annotations & Cross-format Jump-back',
      nonIntrusiveNotice: 'Annotations and excerpts are stored in management metadata only; original bytes remain untouched.',
      listTitle: 'Saved annotations',
      empty: 'No annotations recorded for this file.',
      needsReviewBadge: 'Source changed — review required',
      needsReviewNotice: 'Source file changed; original excerpt is preserved for review and will not silently rebind.',
      preservedExcerptLabel: 'Preserved excerpt',
      sourceFingerprint: sha => `Source SHA ${sha.slice(0, 12)}`,
      jumpAction: 'Jump to anchor',
      jumpFeedback: anchor => `Jumped to ${anchor}`,
      jumpNeedsReviewFeedback: anchor => `Source changed; showing original anchor (${anchor}) for review`,
      kinds: {
        highlight: 'Highlight',
        note: 'Note',
        excerpt: 'Excerpt',
        callout: 'Callout',
        stamp: 'Review stamp',
      },
      formTitle: 'Add annotation',
      kindLabel: 'Annotation type',
      anchorTypeLabel: 'Cross-format anchor type',
      anchorTypes: {
        pdfPageRect: 'PDF page region',
        ofdPageRect: 'OFD page region',
        sheetCell: 'Workbook cell',
        slideRegion: 'Slide region',
        cadPoint: 'CAD layer coordinate',
        imageRect: 'Image region',
        mediaRange: 'Media time range',
        codeLine: 'Code line',
        heading: 'Document heading',
      },
      pageOrLineLabel: 'Page / Line / Coordinate',
      layerOrSheetLabel: 'Layer / Sheet / Label',
      textLabel: 'Annotation text',
      textPlaceholder: 'Enter review note or verification comment',
      excerptLabel: 'Source excerpt (optional)',
      excerptPlaceholder: 'Preserve quoted source snippet for change review',
      submitAction: 'Save annotation',
      submitting: 'Saving…',
      textRequiredError: 'Please enter annotation text.',
      savedFeedback: 'Annotation saved to management metadata; original file untouched.',
    },
    ocr: {
      title: 'Offline OCR & Authorized Content Indexing',
      authNotice: 'All OCR and full-text indexing switches default to OFF and run strictly offline; disabling revokes search scope.',
      defaultOffHint: 'All four indexing toggles are OFF by default and require explicit opt-in.',
      statusRunning: 'Running',
      statusPaused: 'Paused',
      statusDisabled: 'Disabled',
      indexedCount: count => `${count} indexed documents`,
      pauseAction: 'Pause indexing',
      resumeAction: 'Resume indexing',
      refreshAction: 'Refresh status',
      saving: 'Updating authorization settings…',
      savedFeedback: 'Offline indexing authorization settings updated.',
      switches: {
        ocrEnabled: {
          label: 'Offline OCR recognition',
          hint: 'Run local offline OCR on authorized images and scanned PDFs only.',
        },
        officeFullTextEnabled: {
          label: 'Office & document full-text index',
          hint: 'Index text inside authorized Word, spreadsheet, slide, and annotation records locally.',
        },
        archiveIndexEnabled: {
          label: 'Archive contents index',
          hint: 'Read-only indexing of archive directory listings and permitted text entries.',
        },
        snapshotIndexEnabled: {
          label: 'Snapshot full-text index',
          hint: 'Search authorized historical snapshot text and locate original versions.',
        },
      },
    },
    compare: {
      diffTitle: 'File Comparison (Text / Table / Visual)',
      leftRecordLabel: 'Baseline file ID',
      rightRecordLabel: 'Compared file ID',
      kindLabel: 'Comparison mode',
      kinds: {
        text: 'Text & code lines',
        table: 'Spreadsheet cells',
        visual: 'Drawing & visual diff',
        metadata: 'Metadata & hash fallback',
      },
      runDiffAction: 'Compare files',
      runningDiff: 'Comparing…',
      sameBadge: 'Identical',
      differentBadge: 'Differences found',
      addedLinesLabel: 'Added lines',
      removedLinesLabel: 'Removed lines',
      changedLinesLabel: 'Changed lines',
      fallbackNote: 'Unstructured or restricted formats fall back to metadata and digest comparison with uncompared areas noted.',
      diffTargetError: 'Please specify both baseline and compared file IDs.',
      convertTitle: 'Offline Convert & Save as New File',
      noOverwriteNotice: 'Converted output is always saved as a new file; the original remains untouched.',
      fidelityWarning: 'Offline copies do not preserve electronic signature validity; complex layouts, layers, or seals may vary.',
      sourceFormatLabel: 'Source format',
      targetFormatLabel: 'Target format',
      outputNameLabel: 'New output file name',
      outputNamePlaceholder: 'e.g. design-spec.html',
      includeAnnotationsLabel: 'Export copy with annotations',
      convertAction: 'Convert & save as new copy',
      converting: 'Converting offline…',
      outputEmptyError: 'Please enter a new output file name.',
      outputInvalidError: 'Output name cannot contain path separators, control characters, or relative paths.',
      outputSameNameError: 'Output name cannot overwrite the original file; choose a different name.',
      convertSuccess: (outputName, bytes) => `Saved offline copy as ${outputName} (${bytes}); original untouched.`,
    },
    errors: {
      UNSUPPORTED_VERSION: 'Host protocol version is incompatible. Please upgrade the app.',
      SESSION_EXPIRED: 'Session expired. Please reopen the project.',
      INVALID_RECORD_ID: 'Invalid file record ID.',
      INVALID_ANNOTATION_TEXT: 'Annotation text is empty or contains invalid control characters.',
      INVALID_COMPARE_TARGET: 'Invalid file comparison target.',
      INVALID_OUTPUT_NAME: 'Invalid output file name.',
      CONFLICT: 'Target file name already exists; refusing to overwrite original.',
      READ_ONLY: 'Write operations are disabled in read-only mode.',
    },
    loadFailed: 'Failed to load pro preview data. Please retry.',
    saveFailed: 'Save failed; your input has been preserved.',
    actionFailed: 'Action failed. Please retry.',
  },
}

export function formatBytes(bytes: number, language: ProPreviewLanguage): string {
  const formatter = new Intl.NumberFormat(language, { maximumFractionDigits: 1 })
  if (bytes < 1024) return `${formatter.format(bytes)} B`
  if (bytes < 1024 * 1024) return `${formatter.format(bytes / 1024)} KB`
  return `${formatter.format(bytes / (1024 * 1024))} MB`
}

export function formatNumber(value: number, language: ProPreviewLanguage, digits = 2): string {
  return new Intl.NumberFormat(language, {
    minimumFractionDigits: digits,
    maximumFractionDigits: digits,
  }).format(value)
}

export function getAnnotationKindLabel(kind: AnnotationKind, words: ProPreviewWords): string {
  return words.annotations.kinds[kind] ?? kind
}

export function getDiffKindLabel(kind: DiffKind, words: ProPreviewWords): string {
  return words.compare.kinds[kind] ?? kind
}
