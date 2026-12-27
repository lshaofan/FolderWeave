import { useState } from 'react'
import { isPlaceTag, placePrefix } from '../regions/places'
import { Plus, X } from 'lucide-react'
import { hubContactUpsert, type ContactInput, type SaveContact } from '../../bridge/contacts'

const fields = [
  ['name', '姓名', 'Name'], ['org', '单位', 'Organization'], ['title', '职位', 'Position'],
  ['group', '分组', 'Group'], ['phone', '电话', 'Phone'], ['email', '邮箱', 'Email'], ['wechat', '微信', 'WeChat'],
] as const

// 地点和普通标签共用一个有序列表。只替换编辑过的栏位，未改栏的空白、前缀和顺序原样保留。
function mergeTags(previous: string[], ordinary?: string[], locations?: string[]) {
  const regular = ordinary && [...new Set(ordinary)]
  const places = locations && [...new Set(locations)]
  const result: string[] = []
  for (const tag of previous) {
    const replacements = isPlaceTag(tag) ? places : regular
    if (!replacements) result.push(tag)
    else if (replacements.length) result.push(replacements.shift()!)
  }
  return [...result, ...(regular ?? []), ...(places ?? [])]
}

export function ContactEditor({ session, original, revision, save, busy, zh, done }: {
  session: string; original?: ContactInput; revision: number; save: SaveContact; busy: boolean; zh: boolean
  done: (saved: boolean) => void
}) {
  const [values, setValues] = useState(() => Object.fromEntries(fields.map(([field]) => [field, original?.[field] ?? ''])))
  const previousTags = original?.tags ?? []
  const ordinary = previousTags.filter(tag => !isPlaceTag(tag)).join('\n')
  const previousPlaces = previousTags.filter(isPlaceTag).map(tag => tag.slice(placePrefix.length)).join('\n')
  const [tags, setTags] = useState(ordinary)
  const [places, setPlaces] = useState(previousPlaces)
  const tagsChanged = tags !== ordinary || places !== previousPlaces
  const [extra, setExtra] = useState(() => Object.entries(original?.customFields ?? {}))
  const [error, setError] = useState('')
  const patch = (i: number, k: number, value: string) => setExtra(rows => rows.map((pair, n) => {
    if (i !== n) return pair
    return k ? [pair[0], value] : [value, pair[1]]
  }))
  const submit = async () => {
    if (busy || !values.name?.trim()) return
    const pairs = extra.map(([key, value]) => [key.trim(), value.trim()] as const)
    if (pairs.some(([key, value]) => !key || !value) || new Set(pairs.map(([k]) => k)).size !== pairs.length) {
      setError(zh ? '自定义属性需要唯一名称和内容。' : 'Enter a unique name and a value for each field.')
      return
    }
    const lines = (text: string, location: boolean) => {
      const old = new Set(previousTags.filter(tag => isPlaceTag(tag) === location))
      return text.split('\n').map(line => {
        // 旧行只去过一次展示前缀。追加或排序时优先找回对应原串，包括前导空格和重复前缀。
        const raw = location ? placePrefix + line : line
        if (old.has(raw)) return raw
        const value = line.trim()
        return location && value && !value.startsWith(placePrefix) ? placePrefix + value : value
      }).filter(Boolean)
    }
    const regular = tags === ordinary ? undefined : lines(tags, false)
    if (regular?.some(isPlaceTag)) {
      setError(zh ? '请将以“地点：”开头的标签填入公开地点标签。' : 'Move tags starting with “地点：” to Public locations.')
      return
    }
    const locations = places === previousPlaces ? undefined : lines(places, true)
    const nextTags = mergeTags(previousTags, regular, locations)
    if (nextTags.length > 64 || nextTags.some(tag => Array.from(tag).length > 80) || locations?.includes(placePrefix)) {
      setError(zh ? '最多 64 个标签，每个含前缀不超过 80 字。地点不可为空。' :
        'Use up to 64 tags, each up to 80 characters including its prefix. Locations cannot be empty.')
      return
    }
    const input: ContactInput = {
      ...(original && { id: original.id }), ...values, name: values.name.trim(),
      tags: nextTags, customFields: Object.fromEntries(pairs),
    }
    setError('')
    if (await save(revision, guard => hubContactUpsert(session, input, guard))) done(true)
  }
  const changed = fields.some(([field]) => values[field] !== (original?.[field] ?? '')) ||
    tagsChanged || JSON.stringify(extra) !== JSON.stringify(Object.entries(original?.customFields ?? {}))
  return <form data-search-dirty={changed} className="contact-form" autoComplete="off" onSubmit={e => { e.preventDefault(); void submit() }}>
    <fieldset disabled={busy}>
      <div className="contact-fields">
        {fields.map(([field, cn, en]) => <label key={field}>{zh ? cn : en}
          <input className="hub-input" value={values[field]} required={field === 'name'} maxLength={field === 'name' ? 120 : 256}
            autoFocus={field === 'name'} onChange={e => setValues({ ...values, [field]: e.target.value })} />
        </label>)}
        <label>{zh ? '标签' : 'Tags'}<textarea className="hub-textarea" rows={2} value={tags}
          placeholder={zh ? '每行一个标签' : 'One tag per line'} onChange={e => setTags(e.target.value)} /></label>
        <label>{zh ? '公开地点标签' : 'Public locations'}
          <textarea className="hub-textarea" rows={2} value={places} aria-describedby="contact-locations-help"
            aria-label={zh ? '公开地点标签' : 'Public locations'}
            placeholder={zh ? '省 / 市 / 区县，每行一处' : 'Province / City / District, one per line'}
            onChange={e => setPlaces(e.target.value)} />
          <small id="contact-locations-help">{zh
            ? '保存为“地点：…”公开标签，含前缀最多 80 字。勿填私人地址。'
            : 'Saved as public tags with the “地点：” prefix. Up to 80 characters each. Omit private addresses.'}</small>
        </label>
      </div>
      <h3>{zh ? '自定义属性' : 'Custom fields'}</h3>
      {extra.map(([key, value], i) => <div key={i} className="contact-extra">
        <input className="hub-input" aria-label={(zh ? '属性名 ' : 'Field ') + (i + 1)} maxLength={80}
          value={key} placeholder={zh ? '属性名' : 'Field'} onChange={e => patch(i, 0, e.target.value)} />
        <input className="hub-input" aria-label={(zh ? '属性值 ' : 'Value ') + (i + 1)} maxLength={1024}
          value={value} placeholder={zh ? '内容' : 'Value'} onChange={e => patch(i, 1, e.target.value)} />
        <button className="hub-btn" type="button" aria-label={(zh ? '移除属性 ' : 'Remove field ') + (i + 1)}
          onClick={() => setExtra(extra.filter((_, n) => n !== i))}><X size={14} /></button>
      </div>)}
      <button className="hub-btn hub-btn--sm" type="button" disabled={extra.length >= 64}
        onClick={() => setExtra([...extra, ['', '']])}><Plus size={14} />{zh ? '添加属性' : 'Add field'}</button>
      {error && <p role="alert">{error}</p>}
      <footer className="hub-topbar-actions">
        <button className="hub-btn hub-btn--primary" disabled={!values.name?.trim()}>{zh ? '保存联系人' : 'Save contact'}</button>
        <button className="hub-btn" type="button" onClick={() => done(false)}>{zh ? '取消' : 'Cancel'}</button>
      </footer>
    </fieldset>
  </form>
}
