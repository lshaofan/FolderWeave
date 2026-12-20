import type { InboxItem } from '../bridge/inbox'
import type { Words } from './copy'

function suggestedCategory({ format, label }: InboxItem): keyof Words['suggestions'] {
  switch (format) {
    case 'png': case 'jpeg': return 'image'
    case 'file':
      if (/\.(?:pdf|docx?|xlsx?|pptx?|odt|ods|ofd|rtf)$/i.test(label)) return 'document'
      if (/\.(?:png|jpe?g|heic|tiff?|gif|webp)$/i.test(label)) return 'image'
      return 'reference'
    case 'folder': case 'link': case 'code': return format
    default: return 'text'
  }
}

export function categoryFor(items: InboxItem[], words: Words) {
  const categories = new Set(items.map(suggestedCategory))
  for (const category of categories) if (categories.size === 1) return words.suggestions[category]
  return ''
}
