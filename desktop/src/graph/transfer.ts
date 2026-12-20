import type { ContentFormat } from '../bridge/graph'

export type Payload =
  | { type:'menu' }
  | { type:'text'; format:'text'|'code'|'rich'|'link'; content:string }
  | { type:'entry'; name:string; kind:'file'|'folder'; file?:File; image?:'png'|'jpeg'; attach:boolean }
  | { type:'invalid'; reason:'unsupported'|'size'|'many' }

export function validLink(value:string) {
  if (!/^https?:\/\/[^\s]+$/i.test(value)) return false
  try {
    const url = new URL(value)
    return !!url.hostname && !url.username && !url.password
  } catch { return false }
}

export function validContent(format: ContentFormat, value:string) {
  return !!value.trim() && !/[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f\p{Cs}]/u.test(value)
    && (format!=='link' || validLink(value))
    && new TextEncoder().encode(value).length <= (format==='link'?4096:65536)
}

// 只在惰性模板中提取正文。外来的节点、属性和资源地址不进入活动文档。
function richText(html:string) {
  const template = document.createElement('template')
  template.innerHTML = html
  const tree = template.content
  tree.querySelectorAll('style,script,template,iframe,object,embed,svg,math,noscript,link,meta').forEach(el=>el.remove())
  const code=!!tree.querySelector('pre') || tree.firstElementChild?.tagName==='CODE'
  if(!code){
    const marks:Record<string,string>={B:'**',STRONG:'**',EM:'_',I:'_',DEL:'~~',S:'~~'}
    tree.querySelectorAll('b,strong,i,em,s,del,a,li').forEach(el=>{
      if(el.tagName==='LI'){el.prepend('- ');return}
      if(el.tagName==='A'){
        const href=el.getAttribute('href')??''
        if(href.length<=4096&&validLink(href)){el.before('[');el.after(']('+href+')')}
        return
      }
      const mark=marks[el.tagName]
      if(mark){el.before(mark);el.after(mark)}
    })
  }
  tree.querySelectorAll('br').forEach(el=>el.replaceWith('\n'))
  tree.querySelectorAll('div,p,li,pre,tr,h1,h2,h3,h4,h5,h6').forEach(el=>el.after('\n'))
  return { code, text:tree.textContent?.replace(/\n$/,'') ?? '' }
}

export function captureTransfer(data:DataTransfer, paste:boolean): Payload[] {
  const files=Array.from(data.files??[])
  const items=Array.from(data.items??[]).filter(item=>item.kind==='file')
  if (files.length>32 || items.length>32) return [{type:'invalid',reason:'many'}]
  if (items.length || files.length) {
    const entries:Payload[]=[]
    for(let i=0;i<Math.max(items.length,files.length);i++){
      const item=items[i]
      const source=item?.webkitGetAsEntry?.()
      const file=item?.getAsFile?.()??files[i]
      const name=source?.name??file?.name
      if(!name)return [{type:'invalid',reason:'unsupported'}]
      const kind=source?.isDirectory?'folder':'file'
      const image=kind==='file' && file?.type==='image/png'?'png':kind==='file' && file?.type==='image/jpeg'?'jpeg':undefined
      entries.push({type:'entry',kind,file,name,image,attach:paste&&!!image})
    }
    return entries
  }
  const uri=data.getData('text/uri-list')?.split(/\r?\n/).find(line=>line && !line.startsWith('#'))?.trim()
  const plain=data.getData('text/plain')??''
  const html=data.getData('text/html')??''
  if(plain.length>65536 || html.length>524288)return [{type:'invalid',reason:'size'}]
  const rich=html?richText(html):null
  const content=uri || rich?.text.trim() && rich.text || plain || ''
  if(/^file:/i.test(content))return [{type:'invalid',reason:'unsupported'}]
  if(!content.trim())return [{type:'invalid',reason:'unsupported'}]
  if(validLink(content.trim()))return [{type:'text',format:'link',content:content.trim()}]
  const code=rich?.code||data.types?.some(type=>/code|javascript|python|typescript/.test(type))||
    /^\s*(?:const |let |var |function |fn |def |class |import |#include |\x60\x60\x60)/m.test(content)
  return [{type:'text',format:code?'code':rich?'rich':'text',content}]
}
