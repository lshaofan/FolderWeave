export function EntryLabel({ name, file }: { name: string; file: boolean }) {
  const dot = name.lastIndexOf('.')
  const suffix = file && dot > 0 && name.length - dot <= 16 ? name.slice(dot) : ''
  return <bdi className="ov-entry-label" title={name}>
    <span>{suffix ? name.slice(0, dot) : name}</span>{suffix}
  </bdi>
}
