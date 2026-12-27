import type { HubFilePreviewReply } from '../../bridge/hub'
export function technicalWarning(p: HubFilePreviewReply, zh: boolean) {
  if (p.kind === 'cad')
    return zh
      ? '仅显示二维图元，未加载外部参照。测量采用图纸单位。'
      : '2D only. External references are omitted. Measurements use drawing units.'
  if (p.kind === 'image' && p.ext?.toLowerCase() === 'psd') {
    const dimensions = /^\d+\s*×\s*\d+/.exec(p.summary ?? '')?.[0]
    return [
      dimensions,
      zh ? 'PSD 静态合成图，无法切换或编辑图层。' : 'Static PSD composite. Layers cannot be switched or edited.',
    ]
      .filter(Boolean)
      .join(' · ')
  }
}
export function technicalFailure(p: HubFilePreviewReply, zh: boolean) {
  const message = p.summary ?? ''
  if (!/^(psd|dwg|dxf)$/i.test(p.ext)) return
  if (p.kind === 'image')
    return zh ? '无法读取 PSD 合成图，请检查文件。' : 'Unable to read the PSD composite. Check the file.'
  if (p.kind === 'cad')
    return zh ? '图纸数据不完整，无法核实二维图元。' : 'The 2D drawing data could not be verified.'
  if (zh) return message || undefined
  if (message.includes('繁忙')) return 'Preview is busy. Please try again shortly.'
  if (message.includes('超时')) return 'Preview stopped after reaching a time or resource limit.'
  if (message.startsWith('图纸包含多个布局或暂不支持的图元'))
    return 'This drawing contains multiple layouts or unsupported entities. A complete preview and accurate measurements are unavailable. Open it in a local app.'
  if (message.includes('LibreDWG'))
    return 'Install the supported local LibreDWG 0.14 offline component manually, or open this file in a local app.'
  if (message.includes('PSD'))
    return 'No readable PSD composite. Save an 8-bit RGB composite with raw or RLE compression.'
  if (message.includes('超出'))
    return 'File exceeds the ' + (message.match(/\d+ MiB/)?.[0] ?? '') + ' offline preview limit.'
  if (message.includes('隔离')) return 'Isolated preview unavailable. Open this file in a local app.'
  return 'Damaged drawing or no supported 2D entities. 3D preview is unavailable.'
}
