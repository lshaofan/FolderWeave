import { Highlight } from '../SearchFilters'
import type { HubState } from '../bridge/hub'
import type { SearchHit, SearchKind } from '../bridge/hubSearch'
import type { useHubSearch } from './useHubSearch'
import './hubSearch.css'

export const names: Record<SearchKind, [string, string]> = {
  delivery: ['交付记录', 'Delivery'], project: ['项目', 'Project'], file: ['文件', 'File'], folder: ['目录', 'Folder'], contact: ['联系人', 'Contact'],
  todo: ['待办', 'Todo'], knowledge: ['知识库', 'Knowledge'], library: ['资料库', 'Library'], note: ['便签', 'Note'],
  topic: ['主题', 'Topic'], card: ['卡片', 'Card'], link: ['关系', 'Relation'], version: ['版本组', 'Version'], review: ['评审', 'Review'],
}
const errors: Record<string, [string, string]> = {
  INVALID_QUERY: ['表达式有误，请检查字段和值', 'Check the fields and values in your query'],
  CANCELLED: ['检索已取消', 'Search cancelled'], TASK_LIMIT: ['当前任务较多，请稍后再试', 'Busy. Try again shortly'],
  CATALOG_LIMIT: ['超出本地检索上限，请缩小范围', 'Search limit reached. Narrow the scope'],
  STALE_REVISION: ['工作台已变化，请刷新后重试', 'Workspace changed. Refresh before retrying'],
  CHANGED: ['检索内容已变化', 'Search data changed'],
}
export function searchContext(state: HubState, hit: SearchHit, zh: boolean) {
  const project = state.projects.find(p => p.id === hit.projectId)
  const folder = project?.folders.find(f => f.id === hit.folderId)
  const root = folder && project!.folders.filter(f => f.name === folder.name).length > 1
    ? folder.name + ' #' + (project!.folders.indexOf(folder) + 1) : folder?.name
  const page = hit.kind === 'knowledge' ? state.knowledgePages.find(p => !p.trashedAt && p.id === hit.id) : undefined
  const parent = page?.parentId && state.knowledgePages.find(p => p.id === page.parentId && !p.trashedAt)
  const detail = page?.content.slice(0, 140).replace(/\s+/g, ' ').trim()
  const contact = hit.kind === 'contact' && state.contacts?.find(c => c.id === hit.id)
  const library = hit.kind === 'library' && state.libraryItems.find(i => i.id === hit.id)
  return [names[hit.kind][zh ? 0 : 1], project?.name, root, hit.relPath?.join(' / '),
    parent && parent.title, detail, contact && contact.org, library && library.code].filter(Boolean).join(' · ')
}

export function SearchStatus({ zh, search, retry, disabled }: {
  retry: () => void; disabled: boolean; zh: boolean; search: ReturnType<typeof useHubSearch>
}) {
  const { pending, resolving, view, error } = search
  return <div className="hub-search-status" role="status">
    {pending || resolving ? <><span>{zh ? '正在核实…' : 'Checking…'}</span>
      <button className="hub-btn hub-btn--sm" onClick={search.cancel}>{zh ? '取消检索' : 'Cancel search'}</button></>
      : error ? <><span>{errors[error]?.[zh ? 0 : 1] ?? (zh ? '结果已失效或暂不可用' : 'Results expired or unavailable')}</span>
        <button className="hub-btn hub-btn--sm" disabled={disabled} onClick={retry}>{zh ? '重新检索' : 'Retry'}</button></>
        : view && <><span>{view.paused ? (zh ? '本地检索已暂停' : 'Local search paused')
          : (zh ? `匹配 ${view.total} 项` : `${view.total} ${view.total === 1 ? 'match' : 'matches'}`)}</span>
          {view.truncated && <span>{zh ? '仅显示前 100 项' : 'First 100 only'}</span>}
          {view.partial && <span>{zh ? '部分目录未能检索，可能已达上限或目录不可用' : 'Some folders were skipped due to limits or unavailable access'}</span>}
          <button type="button" className="hub-btn hub-btn--sm" onClick={search.retry}>{zh ? '刷新结果' : 'Refresh'}</button>
        </>}
  </div>
}
const sources: Record<string, [string, string]> = {
  name: ['名称', 'Name'], path: ['路径', 'Path'], note: ['备注', 'Note'], tag: ['标签', 'Tag'], body: ['正文', 'Body'],
  delivery: ['交付记录', 'Delivery'], project: ['项目', 'Project'], basic: ['属性', 'Properties'], status: ['状态', 'Status'], ocr: ['OCR', 'OCR'],
}
export function SearchPreview({ children, zh, hit, state, locked, open, reference }: {
  children?: React.ReactNode; zh: boolean; hit: SearchHit; state: HubState; locked: boolean; open: () => void; reference?: () => void
}) {
  return <section className="hub-search-preview" aria-label={zh ? '结果预览' : 'Preview'}>
    <strong>{hit.title || (zh ? '未命名' : 'Untitled')}</strong>
    <small>{searchContext(state, hit, zh)}</small>
    <div><small>{sources[hit.source]?.[zh ? 0 : 1] ?? (zh ? '匹配内容' : 'Match')}</small>
      <p><Highlight value={hit.excerpt} ranges={hit.ranges} /></p></div>
    {children}
    <footer>
      <button type="button" className="hub-btn hub-btn--primary" disabled={locked} onClick={open}>
        {['file', 'folder', 'link', 'topic', 'card'].includes(hit.kind) ? (zh ? '定位到画布' : 'Locate on canvas') : (zh ? '打开' : 'Open')}
      </button>
      {reference && <button type="button" className="hub-btn" disabled={locked} onClick={reference}>
        {zh ? '引用到收集箱' : 'Add to inbox'}</button>}
    </footer>
  </section>
}
