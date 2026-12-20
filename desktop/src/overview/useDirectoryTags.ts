import { useEffect, useRef, useState } from 'react'
import { readMetadata, type Catalog } from '../bridge/catalog'
import { errorCode } from '../bridge/errors'

type Labels = Map<string, string[]>
type Projection = { catalog: Catalog; tags: Labels; versions: Labels; cursor: string; session: string }

function addLabel(labels: Labels, recordId: string, label: string) {
  const values = labels.get(recordId)
  if (!values) labels.set(recordId, [label])
  else if (!values.includes(label)) values.push(label)
}

export function useDirectoryTags(session: string, cursor: string, catalog: Catalog | undefined, onExpired: () => void) {
  const [view, setView] = useState<Projection>()
  const expired = useRef(onExpired)
  expired.current = onExpired

  useEffect(() => {
    setView(undefined)
    if (!catalog?.records.length) return
    const loaded = catalog
    const knownRecords = new Set(loaded.records.map(record => record.id))
    let epoch = 0

    function load() {
      const request = ++epoch
      setView(undefined)
      // 两个作用域只投影当前目录中的记录。名称与属性值仅用于当前视图。
      void Promise.allSettled((['project', 'space'] as const).map(scope =>
        readMetadata(session, cursor, scope))).then(results => {
        if (request !== epoch) return
        const tags: Labels = new Map()
        const versions: Labels = new Map()
        for (const result of results) {
          if (result.status === 'rejected') {
            if (errorCode(result.reason) === 'STALE_SESSION') { expired.current(); return }
            continue
          }
          const data = result.value?.data
          if (data?.version !== 1) continue
          const names = new Map(data.tags.map(tag => [tag.id, tag.name]))
          const fields = (data.fields ?? []).filter(field =>
            (field.name === '版本' || field.name === 'Version') &&
            (field.kind === 'text' || field.kind === 'number' || field.kind === 'singleSelect'))
          for (const record of data.assignments) {
            if (!knownRecords.has(record.recordId)) continue
            for (const id of record.tagIds) {
              const name = names.get(id)
              if (name) addLabel(tags, record.recordId, name)
            }
            for (const field of fields) {
              const version = record.values?.[field.id]?.[0]
              if (version?.trim()) addLabel(versions, record.recordId, version)
            }
          }
        }
        setView({ session, cursor, catalog: loaded, tags, versions })
      })
    }

    function changed(event: Event) {
      // 项目元数据变化由目录索引失效刷新，工作区元数据则不改变目录修订号。
      if ((event as CustomEvent).detail?.kind === 'metadata') load()
    }
    window.addEventListener('folderweave-change', changed)
    load()
    return () => {
      epoch++
      window.removeEventListener('folderweave-change', changed)
    }
  }, [catalog, cursor, session])

  return view && view.catalog === catalog && view.cursor === cursor && view.session === session ? view : undefined
}
