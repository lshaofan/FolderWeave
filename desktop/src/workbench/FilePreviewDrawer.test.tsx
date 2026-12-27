// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import type { HubFilePreviewReply } from '../bridge/hub'
import { FilePreviewDrawer } from './FilePreviewDrawer'

function makePreview(overrides: Partial<HubFilePreviewReply>): HubFilePreviewReply {
  return {
    folderId: 'f1',
    relPath: ['码鸟客户管理服务.xlsx'],
    name: '码鸟客户管理服务.xlsx',
    ext: 'xlsx',
    sizeBytes: 78200,
    modifiedAt: 1743236100,
    kind: 'table',
    mimeType: null,
    streamUrl: null,
    dataUrl: null,
    dataBase64: null,
    text: null,
    language: null,
    lineCount: null,
    pageCount: null,
    pages: [],
    rows: [],
    totalRows: 0,
    sheets: [],
    defaultSheetIndex: 0,
    archiveEntries: [],
    truncated: false,
    warnings: [],
    summary: null,
    ...overrides,
  }
}

describe('FilePreviewDrawer', () => {
  afterEach(() => {
    cleanup()
  })

  it('多工作表 XLSX 自动聚焦含数据的工作表，支持切换工作表且不截断宽行', () => {
    const preview = makePreview({
      defaultSheetIndex: 1,
      rows: [
        ['客户名称', '状态'],
        ['码鸟科技', '服务中', '追加扩展列'],
      ],
      totalRows: 2,
      sheets: [
        {
          name: '数据表',
          rows: [['文本', '单选', '人员', '数字', '日期']],
          totalRows: 1,
          truncated: false,
        },
        {
          name: '客户明细',
          rows: [
            ['客户名称', '状态'],
            ['码鸟科技', '服务中', '追加扩展列'],
          ],
          totalRows: 2,
          truncated: false,
        },
      ],
    })

    render(
      <FilePreviewDrawer
        mode="open"
        targetKind="file"
        folderId="f1"
        folderSummary={null}
        entry={{ name: '码鸟客户管理服务.xlsx', kind: 'file', ext: 'xlsx', sizeBytes: 78200, childCount: null, modifiedAt: 1743236100, relPath: ['码鸟客户管理服务.xlsx'] }}
        preview={preview}
        loading={false}
        error={null}
        language="zh"
        onModeChange={vi.fn()}
      />,
    )

    // 默认选中 defaultSheetIndex=1（客户明细），且渲染超出表头列数的第 3 列
    expect(screen.getByText('码鸟科技')).toBeTruthy()
    expect(screen.getByText('追加扩展列')).toBeTruthy()

    // 切换到仅有表头的第 1 个工作表
    fireEvent.click(screen.getByRole('tab', { name: /数据表/ }))
    expect(screen.getByText('文本')).toBeTruthy()
    expect(screen.getByText(/当前工作表仅有表头，暂无数据行/)).toBeTruthy()
  })
})

const docPage = {
  page: 1, text: '正文', width: 900, height: 600, elements: [
    { kind: 'text', text: '正文', fontSize: 24, bold: true, color:'#234567', align: 'center', x:1000, y:2000, width:4000, height:1000 },
    { kind:'table', rows:[['合同','应付'],['甲方','30']], x:500, y:3000, width:9000, height:2000 },
    { kind:'image', imageDataUrl:'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+/1S8AAAAASUVORK5CYII=', x:500, y:6000, width:2000, height:2000 },
  ],
}
const officeView = (part: Partial<HubFilePreviewReply>, open = vi.fn(), language: 'zh' | 'en' = 'zh') => {
  const preview = makePreview({kind:'document',ext:'doc',pages:[docPage],...part})
  return <FilePreviewDrawer mode="open" targetKind="file" folderId={preview.folderId}
    entry={{ name:preview.name,kind:'file',ext:preview.ext,relPath:preview.relPath,childCount:null,modifiedAt:0,sizeBytes:1 }}
    preview={preview} loading={false} error={null} language={language} onModeChange={vi.fn()} onOpenExternal={open} folderSummary={null}/>
}
describe('受限办公预览', () => {
  afterEach(cleanup)
  it.each(['doc','docx','wps','ofd','ppt','pptx','dps'])('%s 按整页坐标还原图文表格，翻页明确文字降级，切同名文件复位', ext => {
    const slide = ['ppt','pptx','dps'].includes(ext)
    const pages = [docPage, { page:2, text:'第二张文字' }]
    const view = render(officeView({ext,pages}))
    const element = screen.getByText('正文')
    expect(element.style.left).toBe('10%')
    expect(element.style.top).toBe('20%')
    expect(element.style.textAlign).toBe('center')
    expect(screen.getByText('应付')).toBeTruthy()
    expect(screen.getByRole('img').getAttribute('src')).toMatch(/^data:image\/png/)
    expect(screen.queryByText('第二张文字')).toBeNull()
    expect(screen.getByText(ext==='ofd'?/印章显示不代表/:/版式差异/)).toBeTruthy()
    fireEvent.click(screen.getByRole('button',{name:slide?'下一张':'下一页'}))
    expect(screen.getByText('第二张文字')).toBeTruthy()
    expect(screen.getByText(/仅文字/)).toBeTruthy()
    view.rerender(officeView({ext,pages,folderId:'f2'}))
    expect(screen.getByText('应付')).toBeTruthy()
    expect(screen.queryByText('第二张文字')).toBeNull()
  })
  it('不解析外链、脚本或非法画布样式',()=>{
    const evil = 'https://attacker.invalid/capture'
    const shape = {x:0,y:0,width:1000,height:800}
    render(officeView({pages:[{...docPage,elements:[
      {...shape,kind:'image',imageDataUrl:evil}, {...shape,kind:'image',imageDataUrl:'data:image/svg+xml;base64,AAAA'},
      {...shape,kind:'text',text:'<script>attack</script>',color:evil, fill:'url('+evil+')'},
      {...shape,kind:'text',text:'无效位置',x:-1},
    ]}]}))
    expect(screen.getByText('<script>attack</script>')).toBeTruthy()
    expect(document.querySelector('script,img')).toBeNull()
    expect(document.body.innerHTML).not.toContain(evil)
    expect(screen.queryByText('无效位置')).toBeNull()
  })
  it.each(['xls','xlsx','et'])('%s 保留绝对行列、冻结窗格和各工作表图表，不串表',ext=>{
    const rows = [['甲','单价'],['乙','2'],['丙','4']]
    const charts = ['bar','line','pie'].map(kind=>({kind,title:kind+'统计',categories:['乙','丙'],series:[{name:'数量',values:[2,4]}]}))
    render(officeView({kind:'table',ext,rows,sheets:[
      {name:'表一',rows,totalRows:3,truncated:false,frozenRows:1,frozenColumns:1,charts},
      {name:'表二',rows:[['明细']],totalRows:1,truncated:false},
    ]}))
    expect(screen.getByTitle('B2').textContent).toBe('2')
    expect(screen.getByTitle('A3').style.left).not.toBe('')
    expect(screen.getByTitle('B1').style.top).not.toBe('')
    fireEvent.click(screen.getByRole('button',{name:/图表/}))
    for(const chart of charts) expect(screen.getByRole('img',{name:chart.title})).toBeTruthy()
    fireEvent.click(screen.getByRole('tab',{name:/表二/}))
    expect(screen.getByText('明细')).toBeTruthy()
    expect(screen.queryByRole('img')).toBeNull()
  })
  it('只有组件确实缺失才提示本地完整安装包修复，始终可使用本机应用',()=>{
    const open=vi.fn()
    const view=render(officeView({kind:'unsupported',summary:'当前系统缺少受限解析组件',pages:[]},open))
    expect(screen.getByText(/本地完整安装包/)).toBeTruthy()
    fireEvent.click(screen.getByTitle('用本机默认应用打开'))
    expect(open).toHaveBeenCalledOnce()
    view.rerender(officeView({kind:'unsupported',summary:'超限或损坏',pages:[]}))
    expect(screen.queryByText(/本地完整安装包/)).toBeNull()
  })
})

describe('办公快览边界', () => {
  afterEach(cleanup)
  it('重复页号和同名工作表不可唯一定位，禁止沿用原视图', () => {
    const renderPage = render(officeView({pages:[docPage,{...docPage,text:'另一页'}]}))
    expect(screen.getByText(/无法唯一定位/)).toBeTruthy()
    expect(screen.queryByText('正文')).toBeNull()
    const sheet = {name:'相同',rows:[['重复内容']],totalRows:1,truncated:false}
    renderPage.rerender(officeView({kind:'table',ext:'xls',sheets:[sheet,sheet]}))
    expect(screen.getByText(/无法唯一定位/)).toBeTruthy()
    expect(screen.queryByText('重复内容')).toBeNull()
  })
  it('当前表的过长文本仍可核对，冻结窗格可暂时解除', () => {
    const value = '工程项目资料清单'.repeat(12)
    const rows = [[value,'乙'],['甲','丙']]
    render(officeView({kind:'table', ext:'et', sheets:[{name:'清单',rows,totalRows:2,truncated:false,frozenRows:1,frozenColumns:1}]}))
    expect(screen.getByTitle('A1').textContent).toBe(value)
    expect(screen.getByTitle('A1').getAttribute('aria-label')).toContain(value)
    fireEvent.click(screen.getByRole('button',{name:/冻结 1 行 1 列/}))
    expect(screen.getByTitle('A1').style.left).toBe('')
    expect(screen.getByTitle('A1').style.top).toBe('')
  })
})

describe('离线组件反馈', () => {
  afterEach(cleanup)
  it.each([
    ['当前系统无法启动隔离预览。受支持的系统可用本地完整安装包修复，也可选择用本机应用打开。', /full local installer/],
    ['文档损坏、截断或与扩展名不符，请核对文件是否完整。', /damaged/],
    ['文档结构暂不支持或内容被加密，可选择用本机应用打开。', /encrypted/],
    ['隔离预览进程异常结束，可选择用本机应用打开。', /stopped/],
  ] as const)('英文下按实际错误区分：%s',(summary, translated)=>{
    render(officeView({kind:'unsupported', summary, pages:[]}, vi.fn(), 'en'))
    expect(screen.getByText(translated)).toBeTruthy()
    expect(screen.getByTitle('Open with default app')).toBeTruthy()
    if (!summary.includes('本地完整安装包')) expect(screen.queryByText(/installer/)).toBeNull()
  })
})

it('英文文档展示本机分页与图片降级说明，未加载图片资源', () => {
  const view = render(officeView({warnings:['按文档显式分页，行距和换行仅供参考。','部分图片未显示，未加载外部资源。']},vi.fn(),'en'))
  try {
    expect(screen.getByRole('status').textContent).toMatch(/explicit page breaks.*external resources/i)
  } finally { view.unmount() }
})

describe('办公快览的截断范围', () => {
  afterEach(cleanup)
  it.each(['zh','en'] as const)('BI1 是唯一有值的单元格，%s 不误报空表或不支持，可切到未截断的表', language => {
    render(officeView({
      kind:'table', ext:'xlsx', pages:[], rows:[], totalRows:1, truncated:true,
      warnings:['仅显示前 32 张可见工作表。','工作表仅显示前 300 行、60 列范围内的内容。'],
      sheets:[
        {name:'远列', totalRows:1, truncated:true, rows:[]},
        {name:'部分', totalRows:301, truncated:true, rows:[['首行']]},
        {name:'空白', totalRows:0, truncated:false, rows:[]},
      ],
    },vi.fn(),language))
    const zh = language === 'zh'
    const warning = screen.getByRole('status').textContent
    expect(warning).toMatch(zh ? /32 张可见工作表.*300 行、60 列/ : /32 visible sheets.*300 rows.*60 columns/i)
    expect(document.body.textContent).not.toMatch(/当前工作表为空|无法唯一定位|不支持|worksheet is empty|unsupported/i)
    expect(screen.getByText(zh ? /预览范围内没有可显示的单元格/ : /no cells.*preview range/i)).toBeTruthy()
    fireEvent.click(screen.getByRole('tab',{name:/部分/}))
    expect(screen.getByText('首行')).toBeTruthy()
    expect(document.body.textContent).not.toMatch(/仅有表头|only contains a header/i)
    fireEvent.click(screen.getByRole('tab',{name:/空白/}))
    expect(screen.getByText(zh ? /当前工作表为空/ : /worksheet is empty/i)).toBeTruthy()
  })
  it('旧格式用本次返回的 1000 行、128 列限制',()=>{
    render(officeView({kind:'table',ext:'xls',pages:[],sheets:[{name:'界限',totalRows:1,truncated:true,rows:[]}],
      truncated:true,warnings:['工作表仅显示前 1000 行、128 列范围内的内容。']},vi.fn(),'en'))
    expect(screen.getByRole('status').textContent).toMatch(/1000 rows.*128 columns/i)
    expect(document.body.textContent).not.toMatch(/300 rows|worksheet is empty/i)
  })
  it.each([['ofd',200],['pptx',40]] as const)('%s 显示真实页数，越过预览末页不跳转', (ext, limit)=>{
    const pages = Array.from({length:limit},(_,i)=>({page:i+1, text:'预览页'+(i+1)}))
    const total = limit + 1
    render(officeView({ext,pages,pageCount:total,truncated:true,warnings:[`共 ${total} 页，仅显示前 ${limit} 页。`]},vi.fn(),'en'))
    expect(screen.getByText('/ '+total)).toBeTruthy()
    expect(screen.getByRole('status').textContent).toContain('first '+limit)
    const input = screen.getByLabelText(ext==='ofd'?'Page':'Slide') as HTMLInputElement
    expect(input.max).toBe(String(limit))
    fireEvent.change(input,{target:{value:String(limit)}})
    fireEvent.keyDown(input,{key:'Enter'})
    expect(screen.getByRole('button',{name:ext==='ofd'?'Next page':'Next slide'}).matches(':disabled')).toBe(true)
    fireEvent.change(input,{target:{value:String(total)}})
    expect(screen.getByRole('alert').textContent).toMatch(/unavailable/i)
    fireEvent.blur(input)
    expect(input.value).toBe(String(limit))
    expect(screen.getByText('预览页'+limit)).toBeTruthy()
  })
  it('截断旧回执无页数时不得把预览长度冒充总页数',()=>{
    render(officeView({ext:'ofd',pages:[docPage],truncated:true,pageCount:null}))
    expect(screen.queryByText('/ 1')).toBeNull()
    expect(screen.getByText(/仅显示前 1 页/)).toBeTruthy()
  })
  it('组合图形整页退回可读文字并提示版式不可用',()=>{
    render(officeView({ext:'pptx',pages:[{page:1,text:'标题\n分组中文',elements:[]}],warnings:['部分页面仅提取文字，未还原原始版式。']},vi.fn(),'en'))
    expect(screen.getByText(/Text only/)).toBeTruthy()
    expect(screen.getByText(/标题 分组中文/)).toBeTruthy()
    expect(document.querySelector('.office-paper')).toBeNull()
  })
})

it('组合图形只影响部分幻灯片时，在翻到该页之前也提示完整文字降级', () => {
  const view = render(officeView({
    ext:'pptx', pages:[docPage,{page:2,text:'标题\n分组中文',elements:[]}],
    warnings:['部分页面仅提取文字，未还原原始版式。'],
  },vi.fn(),'en'))
  try {
    expect(screen.getByRole('status').textContent).toContain('Some pages are text only')
    fireEvent.click(screen.getByRole('button',{name:'Next slide'}))
    expect(screen.getByText(/标题 分组中文/)).toBeTruthy()
    expect(screen.getByText(/Text only/)).toBeTruthy()
  } finally { view.unmount() }
})
