export const snapshotsCopy = {
  zh: {
    title: '内容快照',
    groupTitle: '本组快照',
    capture: '捕获快照',
    saveCapture: '确认捕获快照',
    loading: '正在读取快照…',
    capturing: '正在捕获快照…',
    captured: '已捕获受保护快照',
    capturedReused: '已捕获快照，已复用同内容正文',
    readonly: '当前为只读模式，无法捕获新快照，仍可查看历史与核验完整性。',
    empty: '暂无快照记录',
    dedupUsage: (size: string) => `去重后占用 ${size}`,
    protectedCount: (snapshots: string, blobs: string) => `共 ${snapshots} 条受保护快照（${blobs} 份正文）`,
    saved: (size: string) => `已节省 ${size}`,
    autoOff: '自动快照已关闭',
    autoOn: '自动快照已开启',
    manualProtected: '手动 · 受保护',
    manual: '手动',
    missingOriginal: '原件失联',
    movedTo: (path: string) => `当前路径：${path}`,
    record: (id: string) => `记录 ${id}`,
    verify: '核验完整性',
    verifying: '正在核验…',
    verifiedOk: '内容完整',
    verifiedFail: '内容校验失败',
    verifyFailed: '无法完成核验，请刷新后重试。',
    files: '选择文件',
    search: '查找文件',
    noFiles: '没有可捕获的文件',
    noMatches: '没有匹配的文件',
    needsFile: '请选择一个可用文件。',
    fileSnapshotCount: (count: string) => `已有 ${count} 条快照`,
    note: '快照备注（可选）',
    notePlaceholder: '例如：定稿前留底',
    noteError: '备注最多 120 个字符，且不能包含控制字符。',
    previous: '上一页',
    next: '下一页',
    failed: '无法读取快照记录，请刷新。',
    insufficientSpace: '磁盘空间不足，未保存快照，请释放空间后重试。',
    limit: '文件超过 200 MB 快照上限或快照记录已达上限。',
    changed: '原件或项目已变化，请刷新后重新选择。',
    operationConflict: '操作编号冲突，请刷新后重新选择。',
    readonlyError: '当前只读或已失去授权，无法捕获快照。',
    rejected: '无法捕获快照，请核对文件状态后重试。',
  },
  en: {
    title: 'Content snapshots',
    groupTitle: 'Group snapshots',
    capture: 'Capture snapshot',
    saveCapture: 'Confirm capture',
    loading: 'Loading snapshots…',
    capturing: 'Capturing snapshot…',
    captured: 'Protected snapshot captured',
    capturedReused: 'Snapshot captured — reused deduplicated content',
    readonly: 'Read-only mode: capturing is unavailable, but you can still inspect history and verify integrity.',
    empty: 'No snapshots yet',
    dedupUsage: (size: string) => `Deduplicated ${size}`,
    protectedCount: (snapshots: string, blobs: string) => {
      const snapLabel = snapshots === '1' ? '1 protected snapshot' : `${snapshots} protected snapshots`
      const blobLabel = blobs === '1' ? '1 content blob' : `${blobs} content blobs`
      return `${snapLabel} (${blobLabel})`
    },
    saved: (size: string) => `Saved ${size}`,
    autoOff: 'Auto snapshots off',
    autoOn: 'Auto snapshots on',
    manualProtected: 'Manual · Protected',
    manual: 'Manual',
    missingOriginal: 'Original missing',
    movedTo: (path: string) => `Current path: ${path}`,
    record: (id: string) => `Record ${id}`,
    verify: 'Verify integrity',
    verifying: 'Verifying…',
    verifiedOk: 'Content intact',
    verifiedFail: 'Content verification failed',
    verifyFailed: 'Couldn’t complete verification. Refresh and try again.',
    files: 'Select file',
    search: 'Find a file',
    noFiles: 'No files available to capture',
    noMatches: 'No matching files',
    needsFile: 'Select an available file.',
    fileSnapshotCount: (count: string) => count === '1' ? '1 snapshot' : `${count} snapshots`,
    note: 'Snapshot note (optional)',
    notePlaceholder: 'e.g. Before final sign-off',
    noteError: 'Notes must be 120 characters or fewer without control characters.',
    previous: 'Previous page',
    next: 'Next page',
    failed: 'Couldn’t read snapshots. Refresh and try again.',
    insufficientSpace: 'Not enough disk space. No snapshot was saved; free up space and try again.',
    limit: 'File exceeds the 200 MB snapshot limit or snapshot metadata limit reached.',
    changed: 'The original file or project changed. Refresh and select again.',
    operationConflict: 'The operation ID conflicts with an earlier request. Refresh and select again.',
    readonlyError: 'Read-only or access lost. Capturing snapshots is unavailable.',
    rejected: 'Couldn’t capture snapshot. Check the file status and try again.',
  },
}

export type SnapshotsLanguage = keyof typeof snapshotsCopy
export type SnapshotsWords = (typeof snapshotsCopy)[SnapshotsLanguage]

const byteUnits = ['B', 'KB', 'MB', 'GB', 'TB'] as const

export function formatBytes(bytes: number, language: SnapshotsLanguage): string {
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
