import { ChevronLeft, Map, Maximize, Minus, Plus, Search, Settings2, Target } from 'lucide-react'
import { type CanvasCopy } from './copy'
import { layoutModes } from './layout'
import { shortcutLabel, shortcutOptions, type Preferences, type Shortcut } from './preferences'
import { groupModes, type GroupMode } from './projection'

type Props = {
  t: CanvasCopy
  prefs: Preferences
  scale: number
  minScale: number
  groupings: ReadonlySet<GroupMode>
  hasSelection: boolean
  allLocked: boolean
  undoable: boolean
  redoable: boolean
  focused: boolean
  searchOpen: boolean
  blocked: boolean
  editMode: boolean
  canEdit: boolean
  canPreview: boolean
  change: (change: Partial<Preferences>) => void
  zoom: (scale: number) => void
  fit: () => void
  focus: () => void
  exit: () => void
  search: () => void
  lock: () => void
  rearrange: (local: boolean) => void
  history: (redo: boolean) => void
  edit: () => void
}

export function CanvasTools(props: Props) {
  const { t, prefs, groupings, change, hasSelection, blocked } = props

  return <>
    <div className="fw-canvas-tools" role="group" aria-label={t.tools}>
      {props.focused && <button type="button" aria-label={t.back} title={t.back} onClick={props.exit}><ChevronLeft/></button>}
      <select aria-label={t.layout} title={t.layout} value={prefs.mode}
        onChange={event => change({ mode: event.target.value as Preferences['mode'] })}>
        {layoutModes.map(mode => <option key={mode} value={mode}>{t[mode]}</option>)}
      </select>
      <select aria-label={t.grouping} title={t.grouping} value={groupings.has(prefs.grouping) ? prefs.grouping : 'none'}
        onChange={event => change({ grouping: event.target.value as GroupMode })}>
        {groupModes.map(grouping => <option key={grouping} value={grouping} disabled={!groupings.has(grouping)}>{t[grouping]}</option>)}
      </select>
      <button type="button" aria-pressed={props.searchOpen} aria-label={t.localSearch} title={t.localSearch} onClick={props.search}><Search/></button>
      <details className="fw-canvas-menu" onKeyDown={event => {
        if (event.key === 'Escape' && !event.nativeEvent.isComposing) {
          event.stopPropagation()
          event.currentTarget.open = false
          event.currentTarget.querySelector('summary')?.focus()
        }
      }}>
        <summary aria-label={t.layoutOptions} title={t.layoutOptions}><Settings2 aria-hidden="true"/></summary>
        <div className="fw-canvas-options">
          <button type="button" disabled={!hasSelection || blocked} onClick={props.lock}>{props.allLocked ? t.unlock : t.lock}</button>
          <button type="button" disabled={blocked} onClick={() => props.rearrange(false)}>{t.rearrange}</button>
          <button type="button" disabled={!hasSelection || blocked} onClick={() => props.rearrange(true)}>{t.rearrangeLocal}</button>
          <button type="button" disabled={!props.undoable || blocked} onClick={() => props.history(false)}>{t.undo}</button>
          <button type="button" disabled={!props.redoable || blocked} onClick={() => props.history(true)}>{t.redo}</button>
          {props.canEdit && <button type="button" disabled={blocked} aria-pressed={props.editMode} onClick={props.edit}>{t.edit}</button>}
          <details>
            <summary>{t.shortcuts}</summary>
            {(['search', 'fit', 'focus', ...(props.canEdit ? ['rename'] : []), ...(props.canPreview ? ['preview'] : [])] as Shortcut[]).map(key =>
              <label key={key}>{key === 'search' ? t.localSearch : t[key]}
                <select value={prefs.shortcuts[key]} onChange={event =>
                  change({ shortcuts: { ...prefs.shortcuts, [key]: event.target.value } })}>
                  {shortcutOptions[key].map(option => <option key={option} value={option}>{shortcutLabel(option)}</option>)}
                </select>
              </label>
            )}
          </details>
        </div>
      </details>
    </div>
    <div className="fw-canvas-zoom" role="group" aria-label={t.zoom}>
      <button type="button" aria-label={t.zoomOut} title={t.zoomOut} disabled={props.scale <= props.minScale}
        onClick={() => props.zoom(props.scale / 1.2)}><Minus/></button>
      <output aria-label={t.zoom}>{Math.round(props.scale * 100)}%</output>
      <button type="button" aria-label={t.zoomIn} title={t.zoomIn} disabled={props.scale >= 2}
        onClick={() => props.zoom(props.scale * 1.2)}><Plus/></button>
      <button type="button" aria-label={t.fit} title={t.fit} onClick={() => props.fit()}><Maximize/></button>
      <button type="button" aria-label={t.focus} title={t.focus} disabled={!hasSelection} onClick={() => props.focus()}><Target/></button>
      <button type="button" aria-label={t.minimap} title={t.minimap} aria-pressed={prefs.minimap}
        onClick={() => change({ minimap: !prefs.minimap })}><Map/></button>
    </div>
  </>
}
