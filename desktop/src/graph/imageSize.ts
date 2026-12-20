// 在 WebView 解码前先应用与宿主相同的像素上限，持久化时仍由宿主重新验证。
export function fitsImage(data:string,format:'png'|'jpeg'){
  const bytes=atob(data)
  const u16=(at:number)=>bytes.charCodeAt(at)*256+bytes.charCodeAt(at+1)
  const u32=(at:number)=>u16(at)*65536+u16(at+2)
  const fits=(w:number,h:number)=>w>0&&h>0&&w<=8192&&h<=8192&&w*h<=16777216
  if(format==='png')return bytes.startsWith('\x89PNG\r\n\x1a\n')&&fits(u32(16),u32(20))
  if(!bytes.startsWith('\xff\xd8'))return false
  let i=2
  while(i+8<bytes.length && bytes[i]==='\xff'){
    const marker=bytes.charCodeAt(i+1)
    if(marker>=0xc0&&marker<=0xc2)return fits(u16(i+7),u16(i+5))
    const len=u16(i+2)
    if(len<2||marker===0xda)return false
    i+=len+2
  }
  return false
}
