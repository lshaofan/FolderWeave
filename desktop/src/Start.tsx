import { collectSource, openTree } from './navigation/directory'
import type { DirectorySource } from './bridge/directoryLinks'
import type { InboxDestination } from './inbox/ReferenceTarget'
import './styles/identity.css'
import { TaskExit } from './TaskExit'
import { Library } from './navigation/Library'
import { resolveHit, type GraphHit } from './bridge/graphSearch'
import { graphKey } from './navigation/bookmarks'
import { lazy, Suspense, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import {
  ListChecks, Command, Inbox, Star, ArrowLeft, ArrowRight, ChevronRight, FileText, FolderClosed, FolderOpen,
  FolderPlus, Languages, Layers, LayoutGrid, PanelsTopLeft, Monitor, NotebookPen, RotateCcw, Shapes, Search, GitFork, X
} from 'lucide-react'
import type { Location as GraphLocation, NodeKind } from './bridge/graph'
import { readOverview, updateOverview } from './bridge/overview'
import { Overview } from './Overview'
import { errorCode } from './bridge/errors'
import { restoreFolder, setWindowDirty, type WindowInitial } from './bridge/layout'
import type { Host } from './bridge/host'
import type { Workspace } from './bridge/workspace'
import { SpaceFile } from './SpaceFile'
import { pendingSpaceFile, listenForSpaceFile, type SpaceView } from './bridge/spaceFile'
import { SearchPage } from './SearchPage'
const CatalogPage = lazy(async () => ({default:(await import('./CatalogPage')).CatalogPage}))
import { Organization } from './Organization'
import type { FolderPage } from './bridge/folder'
import { WorkspacePicker } from './WorkspacePicker'
import { LayoutWorkspace } from './LayoutWorkspace'
import { Folder, folderId, useFolder } from './Folder'
import { navigateList } from './keyboard'
import { examples } from './examples'
import mark from './mark.svg'

import { CommandPalette } from './CommandPalette'
import { useCommands } from './commands/useCommands'
import { shortcutLabel } from './commands/shortcuts'
import { useNavigationTargets, type Destination } from './navigation/targets'
import { readCatalog, readMetadata } from './bridge/catalog'
import { readSmart } from './bridge/smart'
import type { ThemeChange, ThemePreferencesState } from './bridge/platform'
import { createDefaultThemePreferences } from './bridge/platform'
import type { ThemePersistence } from './theme/useThemePreferences'
import { SUITE_CATALOG, SuiteWorkspace, type SuiteId } from './SuiteDrawer'
import { HubShell } from './workbench/HubShell'
import './styles/navigation.css'

const ProjectIdentity = lazy(async () => ({ default: (await import('./ProjectIdentity')).ProjectIdentity }))
const TaskPage = lazy(async () => ({ default: (await import('./TaskPage')).TaskPage }))
const InboxPage = lazy(async () => ({ default: (await import('./InboxPage')).InboxPage }))

const copy = {
  zh: {
    workspaceFile: '工作区文件', failedToOpen: '无法打开工作区文件',
    product: '织档', greeting: '欢迎使用织档', home: '工作台', skip: '跳过引导', show: '显示引导',
    actions: ['打开文件夹', '新建项目', '打开已有项目', '体验示例'],
    later: '暂未开放', sample: '示例项目', language: 'English',
    unsaved: '请返回有草稿标记的文件夹，保存或取消后再继续',
    back: '返回', reset: '重置示例', note: '便笺', local: '本机运行', edit: '仅在本次运行中保留',
  },
  en: {
    workspaceFile: 'Workspace file', failedToOpen: 'Could not open workspace file',
    product: 'FolderWeave', greeting: 'Welcome to FolderWeave', home: 'Workbench', skip: 'Skip introduction', show: 'Show introduction',
    actions: ['Open folder', 'New project', 'Open project', 'Explore sample'],
    later: 'Unavailable', sample: 'Sample project', language: '简体中文',
    unsaved: 'Return to the folder marked with a draft and save or cancel your changes.',
    back: 'Back', reset: 'Reset sample', note: 'Note', local: 'On this device', edit: 'Changes last for this session',
  },
}

const actions = [FolderOpen, FolderPlus, Layers, Shapes]
const icons = [Shapes, FileText, NotebookPen]

export function Start({ host, language, toggle, workspace, onChange, restoreFocus, initial, themePrefs, onThemeChange, themePersistence }: {
  initial: WindowInitial | null
  restoreFocus: boolean
  workspace: Workspace | null
  onChange: (next: Workspace | null) => void
  host: Host
  language: keyof typeof copy
  toggle: () => void
  themePrefs?: ThemePreferencesState
  onThemeChange?: ThemeChange
  themePersistence?: ThemePersistence
}) {
  const [fallbackTheme, setFallbackTheme] = useState<ThemePreferencesState>(() => createDefaultThemePreferences())
  const effectiveTheme = themePrefs ?? fallbackTheme
  const handleThemeChange: ThemeChange = onThemeChange ?? (patch => setFallbackTheme(previous => ({ ...previous, ...patch })))
  const [activeSuite, setActiveSuite] = useState<SuiteId | null>(null)
  const [suiteProjectId, setSuiteProjectId] = useState<string | undefined>(undefined)
  const [hubProjectContext, setHubProjectContext] = useState<string | null>(null)
  useEffect(() => {
    setSuiteProjectId(undefined)
  }, [workspace?.activeId, workspace?.session])
  const hubEnabled = host.capabilities.includes('hub') && !!workspace && !initial
  const suiteTrigger = useRef<HTMLButtonElement>(null)
  const [example, setExample] = useState(0)
  const t = { ...copy[language], ...examples[language][example]! }
  const available = host.capabilities.includes('sample')
  const [sample, setSample] = useState(false)
  const [savingProject, setSavingProject] = useState(false)
  const session = host.capabilities.includes('folder') ? workspace?.session : undefined
  const onExpired = useCallback(() => onChange(null), [onChange])
  const multi = host.capabilities.includes('layout')
  const [drafts, setDrafts] = useState<Record<string, { topic?: boolean; rules?: boolean }>>({})
  const [closeBlocked, setCloseBlocked] = useState(false)
  const dirtySignal = useRef({ dirty: false, pending: Promise.resolve() })
  const dirty = new Set(Object.keys(drafts).filter(id => drafts[id]?.topic || drafts[id]?.rules))
  const folder = useFolder(session, language, onExpired, savingProject, multi, dirty, initial?.page)
  const [tasksOpen, setTasksOpen] = useState(false)
  const tasksTrigger = useRef<HTMLButtonElement>(null)
  const tasksEnabled = host.capabilities.includes('tasks')
  const pendingCopy = folder.page?.identity === 'pending'
  const temporary = !!folder.page?.identity
  const boundPages = useMemo(() => folder.pages.filter(page => !page.identity), [folder.pages])
  function markDirty(id: string, value: boolean, source: 'topic' | 'rules') {
    setDrafts(current => ({ ...current, [id]: { ...current[id], [source]: value } }))
  }
  const [searchOpen,setSearchOpen]=useState(false)
  const [searchSeed,setSearchSeed]=useState({query:'',smartId:''})
  const [inboxDestination,setInboxDestination]=useState<InboxDestination>()
  const [treeFocus,setTreeFocus]=useState<DirectorySource>()
  const [inboxOpen,setInboxOpen]=useState(false)
  const inboxTrigger=useRef<HTMLButtonElement>(null)
  const canCollect=!!session && multi && host.capabilities.includes('inbox')
  const searchTrigger=useRef<HTMLButtonElement>(null)
  const allowSearch=!!session && host.capabilities.includes('search')
  const [catalogPage,setCatalogPage] = useState<FolderPage>()
  const [catalogTemplate,setCatalogTemplate]=useState<Extract<Destination,{kind:'template'}>>()
  function closeCatalog() {
    setCatalogTemplate(undefined)
    setCatalogPage(undefined)
    setEditorDirty(false)
    setProjectRevision(value=>value+1)
  }
  const [editor, setEditor] = useState<{page: FolderPage; generation?: string} | null>(null)
  const [editorDirty, setEditorDirty] = useState(false)
  const [projectRevision, setProjectRevision] = useState(0)
  const organization = multi && host.capabilities.includes('organization')
  const files = multi && host.capabilities.includes('spaceFile')
  const [documentView, setDocumentView] = useState<SpaceView | null>(null)
  const [filePage, setFilePage] = useState(false)
  const [fileDirty, setFileDirty] = useState(false)
  const [openFailed, setOpenFailed] = useState(false)
  const [knowledgeDirty,setKnowledgeDirty]=useState(false)
  // 知识页有独立的逐窗落盘确认，不参与阻止所有窗口退出的一般脏标记。
  const otherDraft=dirty.size > 0 || editorDirty || fileDirty
  const hasDraft = otherDraft || knowledgeDirty
  const [browsers,setBrowsers]=useState<Record<string,'browse'|'locate'>>({})
  const overviewEnabled=multi && host.capabilities.includes('overview') && !initial
  const showOverview=!!folder.page && overviewEnabled && !browsers[folderId(folder.page)]
  const [graphFocus,setGraphFocus]=useState<GraphHit>()
  const graphEnabled=overviewEnabled&&host.capabilities.includes('graph')&&host.capabilities.includes('graphSearch')
  const [canvasVisit, setCanvasVisit] = useState(0)
  const [navigationFailed,setNavigationFailed]=useState(false)
  function showBrowser(page:FolderPage, locate=true) {
    setBrowsers(prev=>({...prev,[folderId(page)]:locate?'locate':'browse'}))
    folder.replace(page)
    setNavigationFailed(false)
  }
  async function switchView(location?:string[]) {
    const page=folder.page
    if(!session||!page||hasDraft||savingProject||folder.busy)return
    setSavingProject(true)
    setNavigationFailed(false)
    try {
      const next=location?.length||page.breadcrumbs.length>1
        ?await restoreFolder(session,page.cursor,location??[]):page
      if(location)showBrowser(next,!!location.length)
      else {
        setBrowsers(prev=>{const copy={...prev};delete copy[folderId(page)];return copy})
        folder.replace(next)
      }
    } catch(reason) {
      if(errorCode(reason)==='STALE_SESSION')onExpired()
      else setNavigationFailed(true)
    } finally {setSavingProject(false)}
  }
  async function locateNode(target: GraphLocation, kind: NodeKind) {
    if (!session || savingProject || folder.busy || hasDraft) return
    const page = target.page
    if (!page || page.tabId !== target.tabId || !folder.pages.some(item => item.tabId === target.tabId)) {
      setNavigationFailed(true)
      return
    }
    setSavingProject(true)
    setNavigationFailed(false)
    try {
      if (target.canvasId) {
        // 宿主可能已从子目录回到根页。即使切图失败也不能继续使用旧游标。
        folder.replace(page, false)
        const state = await readOverview(session, page.cursor)
        if (state.version !== 1 || !state.canvases.some(item => item.id === target.canvasId)) {
          setNavigationFailed(true)
          return
        }
        await updateOverview(session, page.cursor, state.revision, { kind:'canvas', id:target.canvasId })
        setBrowsers(prev => { const copy = {...prev}; delete copy[folderId(page)]; return copy })
        setTreeFocus(undefined)
        setGraphFocus(undefined)
        setCanvasVisit(value => value + 1)
        folder.select(folderId(page))
      } else {
        const directory = kind === 'project' || kind === 'folder' || kind === 'folderReference'
        const locatedName = directory ? undefined : target.path.at(-1)
        showBrowser({...page,locatedName})
      }
    } catch (reason) {
      if (errorCode(reason) === 'STALE_SESSION') onExpired()
      else setNavigationFailed(true)
    } finally { setSavingProject(false) }
  }
  const receive = (view: SpaceView) => {
    setDocumentView(view)
    setOpenFailed(false)
    let select = true
    for (const {page} of view.roots) {
      if (!page) continue
      folder.replace(page, select)
      select = false
      window.dispatchEvent(new CustomEvent('folderweave-change', { detail: { kind: 'layout', layoutKey: page.layoutKey } }))
    }
  }
  const [openRequests, requestOpen] = useState(0)
  const pendingOpen = useRef(false)
  const queuedAgain = useRef(false)
  useEffect(() => {
    const queued = () => requestOpen(value => value + 1)
    return listenForSpaceFile(queued)
  }, [])
  const [pendingPalette,setPendingPalette]=useState<string>()
  const deferOpen = tasksOpen || pendingCopy || sample || inboxOpen || searchOpen || !!editor || !!catalogPage || filePage || !!activeSuite || folder.busy || savingProject || hasDraft
  useEffect(() => {
    if (!files || !session || initial || deferOpen) return
    if (pendingOpen.current) {
      queuedAgain.current = true
      return
    }
    pendingOpen.current = true
    void pendingSpaceFile(session).then(view => {
      if (view) {
        receive(view)
        setFilePage(view.roots.some(root => !root.page))
        queuedAgain.current = true
      }
    }).catch(() => setOpenFailed(true)).finally(() => {
      pendingOpen.current = false
      if (queuedAgain.current) {
        queuedAgain.current = false
        requestOpen(value => value + 1)
      }
    })
  }, [openRequests, deferOpen, files, session, initial])
  async function pickProject(create: boolean) {
    if (hasDraft || folder.busy || savingProject) return
    const page = await folder.run('pick')
    if (page && !page.identity && create) setEditor({ page })
  }
  function closeEditor() {
    if (editor) folder.select(folderId(editor.page))
    setEditorDirty(false)
    setEditor(null)
  }
  useEffect(() => {
    if (!session || !multi || otherDraft === dirtySignal.current.dirty) return
    dirtySignal.current.dirty = otherDraft
    dirtySignal.current.pending = dirtySignal.current.pending
      .then(() => setWindowDirty(session, otherDraft))
      .catch(() => { /* The local guard still preserves edits in the current window. */ })
  }, [otherDraft, multi, session])
  useEffect(() => {
    if (!hasDraft) { setCloseBlocked(false); return }
    const blocked = () => setCloseBlocked(true)
    function warn(event: BeforeUnloadEvent) {
      event.preventDefault()
      event.returnValue = true
    }
    window.addEventListener('beforeunload', warn)
    window.addEventListener('folderweave-close-blocked', blocked)
    return () => {
      window.removeEventListener('beforeunload', warn)
      window.removeEventListener('folderweave-close-blocked', blocked)
    }
  }, [hasDraft])
  const folderButton = useRef<HTMLButtonElement>(null)
  const browsing = !!folder.page
  const previouslyBrowsing = useRef(false)
  useEffect(() => {
    if (previouslyBrowsing.current && !browsing) folderButton.current?.focus()
    previouslyBrowsing.current = browsing
  }, [browsing])
  const hubOverlayActive = sample || browsing || tasksOpen || filePage || searchOpen || inboxOpen || !!editor || !!catalogPage || !!activeSuite
  const inTool=tasksOpen||pendingCopy||inboxOpen||searchOpen||!!editor||!!catalogPage||filePage||sample||!!activeSuite
  const blocked=inTool||temporary||folder.busy||savingProject||hasDraft||!session||(hubEnabled&&!hubOverlayActive)
  function openSearch(query='',smartId='') {
    setSearchSeed({query,smartId})
    setSearchOpen(true)
  }
  function openInbox(){setInboxDestination(undefined);setInboxOpen(true)}
  function inboxForCanvas(target:InboxDestination){
    if(blocked||!canCollect||folder.page?.tabId!==target.tabId)return
    setInboxDestination(target)
    setInboxOpen(true)
  }
  async function addToInbox(source:DirectorySource) {
    if(!session||blocked||!canCollect||workspace?.mode==='readOnly'||folder.page?.tabId!==source.tabId)return 'failed' as const
    setSavingProject(true)
    try {
      await collectSource(session,source)
      return 'added' as const
    } catch(error) {
      if(errorCode(error)==='STALE_SESSION')onExpired()
      if(errorCode(error)==='DUPLICATE_NAME')return 'duplicate' as const
      return 'failed' as const
    } finally {setSavingProject(false)}
  }
  async function locateInTree(source:DirectorySource){
    if(!session||blocked)return
    const page=folder.pages.find(item=>item.tabId===source.tabId)
    if(!page){setNavigationFailed(true);return}
    setSavingProject(true)
    setNavigationFailed(false)
    try{
      if(!await openTree(session,page,source)){setNavigationFailed(true);return}
      setGraphFocus(undefined)
      setTreeFocus(source)
      setBrowsers(previous=>{const next={...previous};delete next[folderId(page)];return next})
      setCanvasVisit(n=>n+1)
      folder.select(folderId(page))
    }catch(error){
      if(errorCode(error)==='STALE_SESSION')onExpired()
      else setNavigationFailed(true)
    }finally{setSavingProject(false)}
  }
  function openSpaceFile(){setOpenFailed(false);setFilePage(true)}
  async function openTarget(target:Destination) {
    if(!session||blocked&&!(target.kind==='graph'&&searchOpen&&!savingProject&&!hasDraft&&!folder.busy))return false
    setSavingProject(true)
    try {
      if(target.kind==='smart'){
        const current=(await readSmart(session)).folders.find(item=>item.id===target.smartId)
        if(!current)return false
        openSearch(current.query,current.id)
        return true
      }
      const hit=target.kind==='graph'?await resolveHit(session,target.hit):undefined
      if(target.kind==='graph'&&!hit)return false
      const page=target.kind==='graph'?folder.pages.find(item=>item.tabId===hit?.tabId):
        folder.pages.find(item=>item.tabId===target.page.tabId&&item.cursor===target.page.cursor)
      if(!page)return false
      if(target.kind==='entry'){
        const catalog=await readCatalog(session,page.cursor)
        const record=catalog?.records.find(item=>item.id===target.recordId&&item.state==='present')
        if(!record)return false
        const file=record.kind==='file'
        const locatedName=file?record.path.at(-1):undefined
        const current=await restoreFolder(session,page.cursor,file?record.path.slice(0,-1):record.path,locatedName)
        showBrowser({...current,locatedName})
        return true
      }
      if(target.kind==='template'){
        const {data}=await readMetadata(session,page.cursor,target.scope)
        if(data?.version!==1||data.scope!==target.scope||!data.templates.some(item=>item.id===target.templateId))return false
        folder.select(folderId(page))
        setCatalogPage(page)
        setCatalogTemplate(target)
        return true
      }
      if(target.kind==='root'){
        folder.select(folderId(page))
        return true
      }
      const canvasId=target.kind==='graph'?target.hit.canvasId:target.canvasId
      const view=await readOverview(session,page.cursor)
      if(view.version!==1||!view.canvases.some(canvas=>canvas.id===canvasId))return false
      const updated=await updateOverview(session,page.cursor,view.revision,{kind:'canvas',id:canvasId})
      if(updated.version!==1||updated.canvasId!==canvasId)return false
      setTreeFocus(undefined)
      setGraphFocus(hit)
      setSearchOpen(false)
      if(hit)commands.record(graphKey(page,hit))
      setBrowsers(prev=>{const next={...prev};delete next[folderId(page)];return next})
      setNavigationFailed(false)
      setCanvasVisit(n=>n+1)
      folder.select(folderId(page))
      return true
    } catch(reason){
      if(errorCode(reason)==='STALE_SESSION')onExpired()
      return false
    } finally {setSavingProject(false)}
  }
  const smart=allowSearch&&host.capabilities.includes('smart')
  const targets=useNavigationTargets({session,pages:boundPages,overview:overviewEnabled,graph:graphEnabled,metadata:multi&&host.capabilities.includes('metadata'),smart,language,onExpired,open:openTarget})
  const suiteTargets = useMemo(
    () =>
      session
        ? SUITE_CATALOG.map((item) => ({
            id: `suite:${item.id}`,
            label: language === 'zh' ? item.zhLabel : item.enLabel,
            detail: language === 'zh' ? item.zhDesc : item.enDesc,
            keywords: item.keywords,
            run: () => setActiveSuite(item.id),
          }))
        : [],
    [session, language],
  )
  const allTargets = useMemo(() => [...(targets.targets ?? []), ...suiteTargets], [targets.targets, suiteTargets])
  const commands=useCommands({
    scope:workspace?.activeId,blocked,targets:allTargets,loading:targets.loading,failed:targets.failed,
    actions:{
      search:allowSearch?(query)=>openSearch(query):undefined,
      open:multi||!browsing?async()=>{await folder.run('pick')}:undefined,
      create:organization&&workspace&&workspace.mode!=='readOnly'?()=>pickProject(true):undefined,
      workspaceFile:files?openSpaceFile:undefined,
      inbox:canCollect?openInbox:undefined,
    },
  })
  useEffect(()=>{
    if(pendingPalette===undefined||blocked)return
    setPendingPalette(undefined)
    commands.show('commands',pendingPalette)
  },[pendingPalette,blocked])
  useEffect(()=>{
    if(!showOverview||graphFocus?.tabId!==folder.page?.tabId)setGraphFocus(undefined)
  },[showOverview,folder.page?.tabId,graphFocus])
  function fromCanvas(target:Destination){
    void openTarget(target).then(ok=>{if(!ok)setNavigationFailed(true)})
  }
  useEffect(()=>{
    if(treeFocus&&(!showOverview||treeFocus.tabId!==folder.page?.tabId))setTreeFocus(undefined)
  },[showOverview,treeFocus,folder.page?.tabId])
  const activeRoot=folder.page?.layoutKey
  const lastVisited=useRef<string | undefined>(undefined)
  useEffect(()=>{
    if(activeRoot && activeRoot!==lastVisited.current)commands.record('root:'+activeRoot)
    lastVisited.current=activeRoot
  },[activeRoot])
  const {recent,pinned,favorites}=commands.preferences
  const [library,setLibrary]=useState(false)
  useEffect(()=>{setLibrary(false)},[showOverview,activeRoot,inTool])
  const libraryButton=useRef<HTMLButtonElement>(null)
  function closeLibrary(){
    setLibrary(false)
    libraryButton.current?.focus()
  }
  const targetKeys=(commands.mode && commands.mode!=='settings')||(library&&!inTool&&browsing) ?
    [...new Set([...recent,...pinned,...favorites])].filter(id=>id.startsWith('entry:')||id.startsWith('topic:')).sort().join(',') : undefined
  useEffect(()=>{targets.setKeys(targetKeys)},[targetKeys,targets.setKeys])
  const [intro, setIntro] = useState(() => localStorage.getItem('folderweave.skipIntro') !== 'true')
  const [selected, setSelected] = useState(0)
  const [notes, setNotes] = useState<Record<number, Record<number, string>>>({})
  const sampleButton = useRef<HTMLButtonElement>(null)
  const leaves = useRef<HTMLDivElement>(null)
  const origin = useRef<number | 'menu' | null>(null)
  // 画面可交互前完成恢复，避免首页首次挂载的延迟 effect 清掉用户刚选中的入口。
  useLayoutEffect(() => {
    if (sample || origin.current === null) return
    const target = origin.current === 'menu'
      ? sampleButton.current
      : leaves.current?.querySelectorAll('button')[origin.current]
    target?.focus()
    origin.current = null
  }, [sample])

  function open(index: number, source: number | 'menu') {
    if (!available) return
    if (!sample) origin.current = source
    setSelected(index)
    setSample(true)
  }

  return <>
    {hubEnabled && workspace && (
      <div style={{ display: hubOverlayActive ? 'none' : 'contents' }}>
        <HubShell
          launcher={{
            intro, status: folder.status, busy: folder.busy || savingProject || hasDraft,
            folder: session ? () => void pickProject(false) : undefined,
            project: session && organization ? () => void pickProject(false) : undefined,
            sample: available ? () => { setExample(0); open(0, 'menu') } : undefined,
            toggle: () => {
              localStorage.setItem('folderweave.skipIntro', String(intro))
              setIntro(!intro)
            },
          }}
          onKnowledgeDirty={setKnowledgeDirty}
          host={host}
          workspace={workspace}
          language={language}
          restoreFocus={restoreFocus}
          suspended={hubOverlayActive}
          themePrefs={effectiveTheme}
          onThemeChange={handleThemeChange}
          themePersistence={themePersistence}
          onWorkspaceChange={onChange}
          onToggleLanguage={toggle}
          onExpired={onExpired}
          onOpenFolderPage={(page, project) => {
            setHubProjectContext(project.name)
            setBrowsers(prev => {
              const next = { ...prev }
              delete next[folderId(page)]
              return next
            })
            folder.replace(page, true)
            setNavigationFailed(false)
          }}
          onOpenLegacySuite={(suite, projectId) => {
            setSuiteProjectId(projectId)
            setActiveSuite(suite)
          }}
          onOpenSpaceFile={openSpaceFile}
        />
      </div>
    )}
    {(!hubEnabled || hubOverlayActive) && <main className="window">
    {hubEnabled && browsing && (
      <div className="hub-return-bar">
        <button
          type="button"
          disabled={hasDraft || savingProject || folder.busy}
          onClick={() => {
            void folder.run('close').then(() => setHubProjectContext(null))
          }}
        >
          <ArrowLeft size={15} />
          <span>
            {hubProjectContext
              ? (language === 'zh' ? `返回「${hubProjectContext}」` : `Back to "${hubProjectContext}"`)
              : (language === 'zh' ? '返回工作台' : 'Back to workbench')}
          </span>
        </button>
        <span style={{ color: 'var(--muted)' }}>
          {language === 'zh' ? '目录浏览、版本组、内容快照、安全批量改名与预览' : 'Folder browser, versions, content snapshots, safe rename & preview'}
        </span>
      </div>
    )}
    <header>
      <img src={mark} width="28" alt="" />
      <strong>{t.product}</strong>
      {workspace && <WorkspacePicker allowManage={host.capabilities.includes('rename')} restoreFocus={restoreFocus} workspace={workspace} language={language}
        onChange={onChange} disabled={tasksOpen || pendingCopy || inboxOpen || searchOpen || !!editor || !!catalogPage || filePage || !!activeSuite || savingProject || folder.busy || hasDraft} disabledReason={hasDraft ? t.unsaved : undefined} />}
      {!hubEnabled && session && !inTool && !temporary && <button className="nav-icon" ref={suiteTrigger}
        aria-label={language==='zh'?'功能中心':'Feature suites'} title={language==='zh'?'功能中心（预览/安全/工作/两库/交付/主题）':'Feature suites (Preview, Safety, Work, Knowledge, Delivery, Themes)'}
        disabled={blocked} onClick={()=>setActiveSuite('platform')}><LayoutGrid/></button>}
      {session && tasksEnabled && !inTool && !temporary && <button className="nav-icon" ref={tasksTrigger}
        aria-label={language==='zh'?'任务中心':'Task center'} title={language==='zh'?'任务中心':'Task center'}
        disabled={blocked} onClick={()=>setTasksOpen(true)}><ListChecks/></button>}
      {session&&multi&&!inTool&&!temporary&&<button className="nav-icon" disabled={blocked}
        aria-label={language==='zh'?'命令面板':'Command palette'} title={(language==='zh'?'命令面板':'Command palette')+' · '+shortcutLabel(commands.bindings.commands)}
        onClick={()=>commands.show('commands')}><Command/></button>}
      {canCollect&&!inTool&&!temporary&&<button className="nav-icon" ref={inboxTrigger} disabled={blocked}
        aria-label={language==='zh'?'收集箱':'Inbox'} title={language==='zh'?'收集箱':'Inbox'} onClick={openInbox}><Inbox/></button>}
      {allowSearch&&!inTool&&!temporary&&<button ref={searchTrigger} className="open-search" disabled={blocked}
        aria-label={language==='zh'?'搜索文件':'Search files'} onClick={()=>openSearch()}>
        <Search/><span>{language==='zh'?'搜索':'Search'}</span><kbd>{shortcutLabel(commands.bindings.search)}</kbd>
      </button>}
      {overviewEnabled && folder.page && !inTool &&
        (showOverview ? <div className="overview-roots">
          {!temporary&&<button ref={libraryButton} title={language==='zh'?'收藏与最近':'Favorites and recent'} aria-label={language==='zh'?'收藏与最近':'Favorites and recent'}
            aria-expanded={library} onClick={()=>setLibrary(value=>!value)}><Star/></button>}
          <button aria-label={t.actions[0]} title={t.actions[0]} disabled={hasDraft||savingProject||folder.busy}
            onClick={()=>folder.run('pick')}><FolderPlus/></button>
          {folder.pages.length>1&&<select aria-label={language==='zh'?'已打开的文件夹':'Open folders'}
            disabled={hasDraft||savingProject||folder.busy} value={folderId(folder.page)} onChange={e=>folder.select(e.target.value)}>
            {folder.pages.map((p,i)=><option key={folderId(p)} value={folderId(p)}>{i+1}. {p.breadcrumbs[0]}</option>)}
          </select>}
          <button aria-label={language==='zh'?'关闭文件夹':'Close folder'} disabled={hasDraft||savingProject||folder.busy}
            onClick={()=>folder.run('close')}><X/></button>
        </div>:<button className="overview-back" aria-label={language==='zh'?'目录总览':'Folder overview'}
          disabled={hasDraft||savingProject||folder.busy} onClick={()=>switchView()}><GitFork/><span>{language==='zh'?'目录总览':'Folder overview'}</span></button>)}
      {files && session && !inTool && !temporary &&
        <button disabled={folder.busy || savingProject || hasDraft} className="open-space-file" aria-label={t.workspaceFile} title={t.workspaceFile} onClick={openSpaceFile}>
          <PanelsTopLeft /><span>{t.workspaceFile}</span></button>}
      {sample && <><ChevronRight size={15} /><span>{t.name}</span></>}
      <button className="language" onClick={toggle}><Languages />{t.language}</button>
    </header>
    {session && tasksEnabled && <TaskExit session={session} language={language} onExpired={onExpired}/>}
    {tasksOpen && session && <Suspense fallback={<p role="status">{language==='zh'?'正在读取任务…':'Reading tasks…'}</p>}>
      <TaskPage session={session} language={language} cursor={folder.page?.cursor} folderLabel={folder.page?.breadcrumbs[0]}
        onExpired={onExpired} onClose={()=>{ setTasksOpen(false); requestAnimationFrame(()=>tasksTrigger.current?.focus()) }}/>
    </Suspense>}
    {pendingCopy && session && folder.page && !inboxOpen && !filePage && !editor && !searchOpen && !catalogPage &&
      <Suspense fallback={<p role="status">{language==='zh'?'正在核对项目…':'Checking project…'}</p>}>
      <ProjectIdentity page={folder.page} key={folder.page.cursor} session={session} language={language} onExpired={onExpired}
        onClose={()=>void folder.run('close')} onBusy={setSavingProject} onResolved={next=>folder.replace(next)}/></Suspense>}
    <CommandPalette commands={commands} language={language}/>
    {inboxOpen&&session&&<Suspense fallback={<p role="status">{language==='zh'?'正在打开收集箱…':'Opening inbox…'}</p>}>
      <InboxPage destination={inboxDestination} session={session} pages={boundPages} active={folder.page??undefined} language={language}
        readOnly={workspace?.mode==='readOnly'} onPick={()=>folder.run('pick',undefined,true)}
        onDirty={setEditorDirty} onBusy={setSavingProject} onExpired={onExpired}
        onClose={()=>{setEditorDirty(false);setInboxOpen(false);if(!inboxDestination)requestAnimationFrame(()=>inboxTrigger.current?.focus())}}/>
    </Suspense>}
    {closeBlocked && <div className="layout-notice" role="alert">{t.unsaved}</div>}
    {openFailed && <div className="layout-notice" role="alert">{t.failedToOpen}</div>}
    {searchOpen&&session&&<SearchPage
      onCommands={query=>{setPendingPalette(query);setSearchOpen(false)}}
      onJump={graphEnabled?hit=>openTarget({kind:'graph',hit}):undefined} bookmarks={host.capabilities.includes('catalog')?commands:undefined} initial={searchSeed} onRefresh={folder.syncPage} smart={smart} onDirty={setEditorDirty} session={session} pages={boundPages} active={folder.page} language={language}
      onExpired={onExpired} onClose={()=>{setSearchOpen(false);requestAnimationFrame(()=>searchTrigger.current?.focus())}}
      onLocate={next=>{showBrowser(next);setSearchOpen(false)}}/>}
    {filePage && session && <SpaceFile session={session} document={documentView} pages={folder.pages} language={language}
      readOnly={workspace?.mode === 'readOnly'} onChange={receive} onDirty={setFileDirty}
      onBusy={setSavingProject} onExpired={onExpired} onClose={() => { setFileDirty(false); setFilePage(false) }} />}
    {catalogPage && session && <Suspense fallback={<p role="status">{language==='zh'?'正在打开目录…':'Opening catalog…'}</p>}><CatalogPage versions={host.capabilities.includes('versions')} rename={host.capabilities.includes('rename')} manage={workspace?.mode==='manage'} fileReview={host.capabilities.includes('fileReview')} initialTemplate={catalogTemplate} session={session} cursor={catalogPage.cursor} language={language}
      tabId={catalogPage.tabId} layoutKey={catalogPage.layoutKey} onRefresh={()=>{closeCatalog();void folder.run('refresh')}}
      onClose={closeCatalog} onBusy={setSavingProject} onDirty={setEditorDirty} onExpired={onExpired}
      onLocate={next=>{folder.replace(next);closeCatalog()}} /></Suspense>}
    {editor && session && <Organization session={session} cursor={editor.page.cursor} language={language}
      generation={editor.generation} onDirty={setEditorDirty} onSavingChange={setSavingProject} onExpired={onExpired}
      onPickFolder={() => folder.run('pick', undefined, true)}
      onSaved={() => { setProjectRevision(value => value + 1); closeEditor() }} onClose={closeEditor} />}
    {activeSuite && session && <SuiteWorkspace
      activeSuite={activeSuite}
      onSelectSuite={setActiveSuite}
      onClose={() => { setActiveSuite(null); setSuiteProjectId(undefined); requestAnimationFrame(() => suiteTrigger.current?.focus()) }}
      session={session}
      cursor={folder.page?.cursor ?? ''}
      projectId={suiteProjectId}
      language={language}
      readOnly={workspace?.mode === 'readOnly'}
      currentVersion={host.version}
      themePrefs={effectiveTheme}
      onThemeChange={handleThemeChange}
      onExpired={onExpired}
    />}
    {browsing ? multi && session
      ? folder.pages.map(page => {
        const id = folderId(page)
        if (overviewEnabled && (!browsers[id] || page.identity)) {
          if ((inTool && !tasksOpen) || page!==folder.page) return null
          return <div className="overview-frame" key={id} hidden={tasksOpen} style={tasksOpen ? { display: "none" } : undefined}>
            {folder.status}
            {library&&<aside className="overview-library" onKeyDown={event=>{if(event.key==='Escape')closeLibrary()}}>
              <Library commands={commands} language={language} open={library} toggle={closeLibrary} drawer/>
            </aside>}
            {navigationFailed&&<div role="alert" className="layout-notice">{language==='zh'?'目录已变化，请刷新后重试':'Folder changed. Refresh and retry.'}
              <button onClick={()=>{setNavigationFailed(false);void folder.run('refresh')}}><RotateCcw/></button></div>}
            <Overview key={canvasVisit} page={temporary ? {...page,layoutKey:undefined} : page} session={session}
              directory={{
                links:!temporary&&graphEnabled&&host.capabilities.includes('directoryLinks'),initial:treeFocus,
                onTree:!temporary&&host.capabilities.includes('directoryLinks')?locateInTree:undefined,
                returnFrom:inboxDestination,restoreInboxFocus:()=>setInboxDestination(undefined),
                onInbox:!temporary&&canCollect&&workspace?.mode!=='readOnly'?inboxForCanvas:undefined,
                onCollect:!temporary&&canCollect&&workspace?.mode!=='readOnly'?addToInbox:undefined,
                onLocate:temporary?undefined:source=>{void openTarget({kind:'entry',page,recordId:source.recordId}).then(ok=>{if(!ok)setNavigationFailed(true)})},
              }}
              metadata={host.capabilities.includes('metadata')} onPick={temporary?undefined:()=>folder.run('pick',undefined,true)}
              graph={host.capabilities.includes('graph') ? {pages:temporary?[page]:boundPages, onLocate:locateNode,
                focus:graphFocus, onJump:!temporary&&graphEnabled?hit=>fromCanvas({kind:'graph',hit}):undefined,
                onOpenSmart:!temporary&&graphEnabled&&smart?id=>fromCanvas({kind:'smart',smartId:id}):undefined, navigationPending:savingProject,
                onLocationAdvanced:(target, cursor)=>folder.syncPage(target.page, cursor)} : undefined} language={language} onExpired={onExpired}
              onBrowse={switchView} onRefresh={()=>void folder.run('refresh')} onDirty={setEditorDirty} onBusy={setSavingProject}/>
          </div>
        }
        const rail = <div className="project-rail" role="group" aria-label={language === 'zh' ? '已打开的文件夹' : 'Open folders'}>
          <button className="pick-folder" aria-label={t.actions[0]} title={t.actions[0]} disabled={folder.busy || savingProject}
            onClick={() => folder.run('pick')}><FolderPlus /><span>{t.actions[0]}</span></button>
          {folder.pages.map(item => {
            const itemId = folderId(item)
            return <button key={itemId} aria-label={item.breadcrumbs[0]} title={item.breadcrumbs[0]} aria-pressed={page === item}
              disabled={folder.busy || savingProject} onClick={() => folder.select(itemId)}>
              <FolderClosed /><bdi>{item.breadcrumbs[0]}</bdi>{dirty.has(itemId) && <span className="draft-mark" role="img"
                aria-label={language === 'zh' ? '草稿未保存' : 'Unsaved draft'} />}
            </button>
          })}
          {page===folder.page&&<Library commands={commands} language={language} open={library} toggle={()=>setLibrary(value=>!value)}/>}
        </div>
        return <LayoutWorkspace key={id} locateCursor={browsers[id]==='locate'?page.cursor:undefined} folder={folder} page={page} session={session} language={language}
          registerCommands={commands.registerLayout} active={!inTool && page === folder.page} readOnly={workspace?.mode === 'readOnly'}
          onCatalog={host.capabilities.includes('catalog')&&host.capabilities.includes('metadata')?()=>setCatalogPage(page):undefined}
          revision={projectRevision} onManage={organization ? generation => setEditor({ page, generation }) : undefined} busy={savingProject} drafts={drafts[id]} rail={rail}
          detached={!!initial} initialTab={initial?.page.tabId === page.tabId ? initial?.tab : undefined}
          projectSession={host.capabilities.includes('project') ? session : undefined}
          onExpired={onExpired} onBusy={setSavingProject} onDirty={(value, source) => markDirty(id, value, source)} capabilities={host.capabilities} />
      })
      : <Folder {...folder} language={language} onExpired={onExpired} savingProject={savingProject} onProjectSaving={setSavingProject}
        projectSession={host.capabilities.includes('project') ? session : undefined} /> : tasksOpen || filePage || searchOpen || inboxOpen || !!activeSuite ? null : <div className={sample ? 'content reading' : 'content'}>
      {!sample && <section className="start">
        <h1>{intro ? t.greeting : t.home}</h1>
        <nav aria-label={t.home} onKeyDown={e => navigateList(e)}>
          {actions.map((Icon, i) => {
            const enabled = (i === 3 && available) || (!!session && !folder.busy && (i === 0 || (organization && (i === 1 || i === 2))))
            return <button key={i} ref={i === 3 ? sampleButton : i === 0 ? folderButton : undefined} aria-disabled={!enabled}
              className={enabled && (session ? i === 0 : i === 3) ? 'primary' : ''}
              onClick={() => { if (enabled) i === 3 ? open(0, 'menu') : void pickProject(i === 1) }}>
              <Icon /><span>{t.actions[i]}</span>
              {enabled || (i === 0 && folder.busy) ? <ArrowRight /> : <small>{t.later}</small>}
            </button>
          })}
        </nav>
        {folder.status}
        <button className="skip" onClick={() => {
          localStorage.setItem('folderweave.skipIntro', String(intro))
          setIntro(!intro)
        }}>{intro ? t.skip : t.show}</button>
      </section>}
      <section className="canvas" aria-label={t.sample}>
        <div className="tools">
          {sample && <button autoFocus onClick={() => setSample(false)}><ArrowLeft />{t.back}</button>}
          {sample ? <select aria-label={t.sample} value={example}
            onChange={event => { setExample(Number(event.target.value)); setSelected(0) }}>
            {examples[language].map((item, index) => <option key={index} value={index}>{item.name}</option>)}
          </select> : <span>{t.sample}</span>}
        </div>
        <div className="tree">
          <div className="root"><FolderClosed />{t.name}</div>
          <div ref={leaves} className="leaves">
            {icons.map((Icon, i) => <button key={i} className="leaf" disabled={!available}
              aria-pressed={sample && i === selected} onClick={() => open(i, i)}>
              <Icon />{t.items[i]}
            </button>)}
          </div>
        </div>
      </section>
      {sample && <aside>
        <h2>{t.items[selected]}</h2>
        <label htmlFor="note">{t.note}</label>
        <textarea id="note" value={notes[example]?.[selected] ?? t.notes[selected]}
          onChange={e => setNotes({ ...notes, [example]: { ...notes[example], [selected]: e.target.value } })} />
        <small>{t.edit}</small>
        <button className="reset" onClick={() => { setNotes({ ...notes, [example]: {} }); setSelected(0) }}>
          <RotateCcw />{t.reset}
        </button>
      </aside>}
    </div>}
    <footer><Monitor size={14} />{t.local}<span>v{host.version}</span></footer>
  </main>}
  </>
}
