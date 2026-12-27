import type { LibraryChoice, LibraryPreview, LibraryRow } from '../../bridge/libraryImport'
import type { HubLibraryItem } from '../../bridge/hub'

export const importErrors = new Map<string, [string, string]>([
  ['LIBRARY_LIMIT', ['本批最多选 100 项，每件 64 MiB，含重复来源共 128 MiB。请分批导入。', 'Split this batch. Select up to 100 items, 64 MiB each and 128 MiB including duplicate sources.']],
  ['DIRECTORY_OVERLAP', ['托管目录与来源不能相同或互相包含，请另选目录。', 'Choose a managed folder that does not overlap the source.']],
  ['STORAGE_MODE_CONFLICT', ['同一内容已有不同的托管设置，请核对原托管目录。', 'Check the existing managed folder for this content.']],
  ['LIBRARY_STAGING_REMAINS', ['未登记资料。托管目录可能留有临时副本，请先核对该目录。', 'No records were added. Check the managed folder for temporary copies.']],
  ['LIBRARY_OUTPUT_UNRECORDED', ['托管副本已写入，登记未完成。请重新预扫相同来源，选用相同内容和托管目录后继续。', 'Copies were written but registration is incomplete. Rescan the same source and select the same content and managed folder to resume.']],
  ['MANAGED_COPY_CHANGED', ['原托管副本已变化，无法接续。请核对文件，未覆盖原副本。', 'The managed copy changed. Check it before continuing. No copy was overwritten.']],
  ['DROP_UNAVAILABLE', ['无法打开拖放面板，请选择来源目录。', 'Drop panel unavailable. Choose a source folder instead.']],
])

export function importError(code: string, zh: boolean) {
  const known = importErrors.get(code)
  if (known) return known[zh ? 0 : 1]
  switch (code) {
    case 'SCAN_LIMIT':
      return zh ? '预扫目录过大。最多 2,000 个文件，单件 64 MiB，合计 1 GiB。请改选文件或子目录较少的目录。' :
        'Scan limit exceeded. Choose a smaller folder with fewer subfolders, up to 2,000 files, 64 MiB each and 1 GiB total.'
    case 'STALE_REVISION': case 'STALE_SESSION': case 'OPERATION_CONFLICT':
      return zh ? '工作台已变化，请刷新工作台后重新预扫。' : 'The workspace changed. Refresh and scan again.'
    case 'SOURCE_CHANGED': case 'IDENTITY_CHANGED':
      return zh ? '来源已变化，请核对文件并重新预扫。' : 'Source changed. Check the files and scan again.'
    case 'UNBOUND': case 'NOT_FOUND': case 'VOLUME_OFFLINE': case 'ACCESS_DENIED':
      return zh ? '无法核实目录或资料。请检查连接、访问权限和目录规模后重新选择。' : 'Check the connection, access and folder size, then select again.'
    case 'INVALID_INPUT':
      return zh ? '请核对名称、编号、类别和所选项目。' : 'Check the titles, codes, categories and projects.'
    case 'UNSUPPORTED_PLATFORM':
      return zh ? '当前平台不支持该操作。' : 'This operation is unavailable on this platform.'
    default: return zh ? '未能核实操作结果。请先检查资料库与托管目录。' : 'Could not verify the result. Check the library and managed folder.'
  }
}
export const group = (row: LibraryRow) => row.duplicateOf ?? row.rowId
export function makeBatch(preview: LibraryPreview, existing: Map<string, HubLibraryItem>) {
  const selected = new Map<string, string>()
  const choices = preview.items.map(row => {
    const item = row.existingItemId ? existing.get(row.existingItemId) : undefined
    if (!row.duplicateOf && selected.size < 100) selected.set(row.rowId, row.rowId)
    const { rowId, title, code, typeId } = row
    // 已登记内容只追加来源和项目。引用请求不会降级或核验已有托管副本。
    const choice: LibraryChoice = { rowId, title: item?.title ?? title, code: item?.code ?? code,
      typeId: item?.typeId ?? typeId, storageMode: 'reference' }
    return choice
  })
  return { selected, choices }
}
export function summary(preview: LibraryPreview, selected: Map<string,string>, choices: LibraryChoice[]) {
  const selectedIds = new Set(selected.values())
  const items = choices.filter(i => selectedIds.has(i.rowId))
  const sources = preview.items.filter(row => selected.has(group(row)))
  const bytes = sources.reduce((sum, row) => sum + row.size, 0)
  const types = new Set(preview.types.map(t => t.id))
  const encoder = new TextEncoder()
  const invalid = items.find(i => !i.title.trim() || encoder.encode(i.title).length > 1024 ||
    encoder.encode(i.code).length > 256 || !types.has(i.typeId) || /\p{Cc}/u.test(i.title + i.code))
  const tooLarge = bytes > 128 * 1024 * 1024 || items.length > 100 || sources.some(row => row.size > 64 * 1024 * 1024)
  return { items, bytes, invalid, tooLarge, sources, managed: items.some(i => i.storageMode === 'managed_copy') }
}
