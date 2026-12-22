import { memo } from 'react'

export type FileTypeIconProps = {
  kind: 'folder' | 'file' | 'link' | 'other'
  name: string
  ext?: string
  size?: number
  className?: string
}

type DocSpec = {
  body: string
  fold: string
  label?: string
  lines?: boolean
}

function normalizeExt(name: string, ext?: string): string {
  if (ext && ext.trim()) return ext.trim().toLowerCase().replace(/^\./, '')
  const dot = name.lastIndexOf('.')
  if (dot <= 0 || dot === name.length - 1) return ''
  return name.slice(dot + 1).toLowerCase()
}

function classifyDocument(ext: string): { type: 'image' | 'video' | 'audio' | 'doc'; spec?: DocSpec } {
  if (['png', 'jpg', 'jpeg', 'webp', 'gif', 'svg', 'heic', 'bmp', 'tif', 'tiff', 'ico', 'avif', 'psd'].includes(ext)) {
    return { type: 'image' }
  }
  if (['mp4', 'mov', 'mkv', 'avi', 'webm', 'm4v', 'wmv', 'flv'].includes(ext)) {
    return { type: 'video' }
  }
  if (['mp3', 'wav', 'flac', 'm4a', 'aac', 'ogg', 'wma'].includes(ext)) {
    return { type: 'audio' }
  }
  if (ext === 'pdf') {
    return { type: 'doc', spec: { body: '#DC3B3E', fold: '#A82629', label: 'PDF' } }
  }
  if (ext === 'ofd') {
    return { type: 'doc', spec: { body: '#C82D42', fold: '#921D2D', label: 'OFD' } }
  }
  if (['xls', 'xlsx', 'xlsm', 'xlsb', 'numbers'].includes(ext)) {
    return { type: 'doc', spec: { body: '#1E8E4F', fold: '#146939', label: 'XLS' } }
  }
  if (ext === 'csv') {
    return { type: 'doc', spec: { body: '#1E8E4F', fold: '#146939', label: 'CSV' } }
  }
  if (['doc', 'docx', 'wps', 'rtf', 'pages'].includes(ext)) {
    return { type: 'doc', spec: { body: '#2B6DE0', fold: '#1D4FA8', label: 'DOC' } }
  }
  if (['ppt', 'pptx', 'key'].includes(ext)) {
    return { type: 'doc', spec: { body: '#E05A2B', fold: '#B34018', label: 'PPT' } }
  }
  if (['dwg', 'dxf', 'rvt', 'skp', 'step', 'stp', 'iges'].includes(ext)) {
    return { type: 'doc', spec: { body: '#0D9488', fold: '#0F6F66', label: ext === 'dwg' ? 'DWG' : 'CAD' } }
  }
  if (['zip', 'rar', '7z', 'tar', 'gz', 'bz2', 'xz', 'dmg', 'iso'].includes(ext)) {
    return { type: 'doc', spec: { body: '#B46914', fold: '#8A4E0B', label: ext === '7z' ? '7Z' : 'ZIP' } }
  }
  if (['md', 'markdown'].includes(ext)) {
    return { type: 'doc', spec: { body: '#4F5D75', fold: '#374151', label: 'MD' } }
  }
  if (['json', 'yaml', 'yml', 'toml', 'xml', 'ini', 'conf'].includes(ext)) {
    return { type: 'doc', spec: { body: '#525866', fold: '#3A3F4B', lines: true } }
  }
  if (['js', 'jsx', 'ts', 'tsx', 'rs', 'py', 'go', 'java', 'c', 'cpp', 'h', 'html', 'css', 'scss', 'sql', 'sh'].includes(ext)) {
    return { type: 'doc', spec: { body: '#4B5563', fold: '#323A46', label: ext.slice(0, 3).toUpperCase() } }
  }
  if (['txt', 'log'].includes(ext)) {
    return { type: 'doc', spec: { body: '#64748B', fold: '#475569', lines: true } }
  }
  if (['fwspace', 'fwproject', 'fwcanvas', 'fwbackup', 'fwtheme'].includes(ext)) {
    return { type: 'doc', spec: { body: '#4654C8', fold: '#313D99', label: 'FW' } }
  }
  return {
    type: 'doc',
    spec: {
      body: '#6B7280',
      fold: '#4B5563',
      label: ext ? ext.slice(0, 3).toUpperCase() : undefined,
      lines: !ext,
    },
  }
}

export const FileTypeIcon = memo(function FileTypeIcon({
  kind,
  name,
  ext: extProp,
  size = 48,
  className,
}: FileTypeIconProps) {
  if (kind === 'folder') {
    return (
      <svg
        width={size}
        height={size}
        viewBox="0 0 64 64"
        fill="none"
        className={className}
        aria-hidden="true"
        style={{ flexShrink: 0, display: 'block' }}
      >
        <path
          d="M8 17C8 13.6863 10.6863 11 14 11H24.6C26.4 11 28.1 11.8 29.2 13.2L31.4 16H50C53.3137 16 56 18.6863 56 22V26H8V17Z"
          fill="#F59E0B"
        />
        <rect x="8" y="20" width="48" height="33" rx="6" fill="#FB9F0B" />
        <path
          d="M8 25C8 22.2386 10.2386 20 13 20H51C53.7614 20 56 22.2386 56 25V26.5H8V25Z"
          fill="#FBBF24"
          opacity="0.55"
        />
      </svg>
    )
  }

  const ext = normalizeExt(name, extProp)
  const classified = classifyDocument(ext)

  if (classified.type === 'image') {
    return (
      <svg
        width={size}
        height={size}
        viewBox="0 0 64 64"
        fill="none"
        className={className}
        aria-hidden="true"
        style={{ flexShrink: 0, display: 'block' }}
      >
        <rect x="9" y="11" width="46" height="42" rx="7" fill="#0EA5E9" />
        <circle cx="22.5" cy="24" r="4.5" fill="#FEF08A" />
        <path d="M13 46L26 32L35 41L42 34L51 46H13Z" fill="#E0F2FE" />
      </svg>
    )
  }

  if (classified.type === 'video') {
    return (
      <svg
        width={size}
        height={size}
        viewBox="0 0 64 64"
        fill="none"
        className={className}
        aria-hidden="true"
        style={{ flexShrink: 0, display: 'block' }}
      >
        <rect x="9" y="12" width="46" height="40" rx="8" fill="#6D28D9" />
        <path d="M27 23.5L42 32L27 40.5V23.5Z" fill="#FFFFFF" />
      </svg>
    )
  }

  if (classified.type === 'audio') {
    return (
      <svg
        width={size}
        height={size}
        viewBox="0 0 64 64"
        fill="none"
        className={className}
        aria-hidden="true"
        style={{ flexShrink: 0, display: 'block' }}
      >
        <rect x="9" y="12" width="46" height="40" rx="8" fill="#DB2777" />
        <path
          d="M27 41V24L43 21V38"
          stroke="#FFFFFF"
          strokeWidth="3.2"
          strokeLinecap="round"
          strokeLinejoin="round"
        />
        <circle cx="24" cy="41" r="4" fill="#FFFFFF" />
        <circle cx="40" cy="38" r="4" fill="#FFFFFF" />
      </svg>
    )
  }

  const spec = classified.spec ?? { body: '#6B7280', fold: '#4B5563', lines: true }
  const compact = size <= 24

  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 64 64"
      fill="none"
      className={className}
      aria-hidden="true"
      style={{ flexShrink: 0, display: 'block' }}
    >
      {/* Folded-corner document body */}
      <path
        d="M15 9C15 6.79086 16.7909 5 19 5H39L51 17V55C51 57.2091 49.2091 59 47 59H19C16.7909 59 15 57.2091 15 55V9Z"
        fill={spec.body}
      />
      {/* Top-right folded triangle */}
      <path d="M39 5L51 17H42C40.3431 17 39 15.6569 39 14V5Z" fill={spec.fold} />
      {spec.label && !compact ? (
        <text
          x="33"
          y="42"
          textAnchor="middle"
          fill="#FFFFFF"
          fontSize={spec.label.length >= 4 ? '11' : '13'}
          fontWeight="700"
          fontFamily="system-ui, -apple-system, sans-serif"
          letterSpacing="0.03em"
        >
          {spec.label}
        </text>
      ) : (
        <>
          <rect x="23" y="29" width="20" height="3.6" rx="1.8" fill="#FFFFFF" opacity="0.92" />
          <rect x="23" y="37" width="14" height="3.6" rx="1.8" fill="#FFFFFF" opacity="0.72" />
        </>
      )}
    </svg>
  )
})
