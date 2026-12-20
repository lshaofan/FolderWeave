import { Fragment } from 'react'

// 只解释导入器产生的行内标记。链接地址始终为文字，不创建可导航元素。
function inline(text:string){
  return text.split(/(\*\*[^*\n]+\*\*|_[^_\n]+_|~~[^~\n]+~~|\[[^\[\]\n]+\]\(https?:\/\/[^()\s]+\))/gi).map((part,i)=>{
    if(i%2===0)return part
    if(part.startsWith('**'))return <strong key={i}>{part.slice(2,-2)}</strong>
    if(part.startsWith('_'))return <em key={i}>{part.slice(1,-1)}</em>
    if(part.startsWith('~~'))return <s key={i}>{part.slice(2,-2)}</s>
    const at=part.indexOf('](')
    return <Fragment key={i}><u>{part.slice(1,at)}</u> ({part.slice(at+2,-1)})</Fragment>
  })
}
export function RichText({content}:{content:string}){
  return <div className="fw-graph-preview-text">{content.split('\n').map((line,i)=>
    <Fragment key={i}>{i>0&&'\n'}{line.startsWith('- ')?'• ':''}{inline(line.replace(/^- /,''))}</Fragment>)}</div>
}
