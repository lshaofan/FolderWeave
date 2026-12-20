import { useEffect, useRef, useState, type DragEvent, type RefObject } from 'react'
import { GripVertical, Plus, X } from 'lucide-react'
import { errorCode } from '../bridge/errors'
import { readSmart, type SmartFolder } from '../bridge/smart'
import { dismissOnEscape } from './NodeEditor'

type Language = 'zh' | 'en'
type Target = Pick<SmartFolder, 'id' | 'name'>
export const smartTransfer = 'application/x-folderweave-smart-folder'
export const smartGraphCopy = {
  zh: { title: '智能文件夹', empty: '当前工作空间还没有智能文件夹。', loading: '正在读取智能文件夹…',
    failed: '无法读取智能文件夹。', retry: '重新读取', close: '关闭', open: '打开智能文件夹',
    add: (name: string) => '添加' + name + '到画布',
    stale: '搜索结果已变化，请重新搜索。' },
  en: { title: 'Smart folders', empty: 'No smart folders in this workspace.', loading: 'Loading smart folders…',
    failed: 'Could not load smart folders.', retry: 'Reload', close: 'Close', open: 'Open smart folder',
    add: (name: string) => 'Add ' + name + ' to canvas',
    stale: 'Search result changed. Search again.' },
}

export function useSmartTargets(session: string, visible: boolean, onExpired: () => void) {
  const [snapshot, setSnapshot] = useState<{ session: string; targets: Target[]; failed?: boolean }>()
  const [attempt, setAttempt] = useState(0)
  const expire = useRef(onExpired)
  expire.current = onExpired
  useEffect(() => {
    setSnapshot(undefined)
    if (!visible) return
    let epoch = 0
    function load() {
      const token = ++epoch
      setSnapshot(undefined)
      void readSmart(session).then(view => {
        if (epoch !== token) return
        setSnapshot({ session, targets: view.folders.map(({ id, name }) => ({ id, name })) })
      }).catch(reason => {
        if (epoch !== token) return
        if (errorCode(reason) === 'STALE_SESSION') expire.current()
        else setSnapshot({ session, targets: [], failed: true })
      })
    }
    load()
    window.addEventListener('folderweave-smart', load)
    return () => { epoch++; window.removeEventListener('folderweave-smart', load) }
  }, [session, visible, attempt])
  const current = visible && snapshot?.session === session ? snapshot : undefined
  return { loading: !current, failed: !!current?.failed, targets: current?.targets ?? [],
    reload: () => { setSnapshot(undefined); setAttempt(value => value + 1) } }
}

export function SmartTargets({ language, source, disabled, busy, drag, onClose, onAdd }: {
  language: Language; source: ReturnType<typeof useSmartTargets>; disabled: boolean; busy: boolean
  drag: RefObject<string | undefined>; onClose: () => void; onAdd: (id: string) => void
}) {
  const t = smartGraphCopy[language]
  const close = useRef<HTMLButtonElement>(null)
  useEffect(() => { close.current?.focus() }, [])

  function dragStart(id: string, event: DragEvent<HTMLButtonElement>) {
    if (disabled) { event.preventDefault(); return }
    drag.current = id
    event.dataTransfer.setData(smartTransfer, id)
    event.dataTransfer.effectAllowed = 'copy'
  }

  return <aside className="fw-graph-panel fw-graph-smart" aria-label={t.title}
    onKeyDown={event => dismissOnEscape(event, busy, onClose)}>
    <div className="fw-graph-smart-heading">
      <h4>{t.title}</h4>
      <button type="button" ref={close} aria-label={t.close} disabled={busy} onClick={onClose}><X aria-hidden="true"/></button>
    </div>
    {source.loading ? <p role="status">{t.loading}</p>
      : source.failed ? <div role="alert"><p>{t.failed}</p><button type="button" onClick={source.reload}>{t.retry}</button></div>
        : source.targets.length === 0 ? <p role="status">{t.empty}</p>
          : <ul>{source.targets.map(target => <li key={target.id}>
            <button type="button" draggable={!disabled} disabled={disabled} title={target.name} aria-label={t.add(target.name)}
              onDragStart={event => dragStart(target.id, event)} onDragEnd={() => { drag.current = undefined }}
              onClick={() => onAdd(target.id)}>
              <GripVertical aria-hidden="true"/><bdi>{target.name}</bdi><Plus aria-hidden="true"/>
            </button>
          </li>)}</ul>}
  </aside>
}
