import type { Language } from './preferences'

export const canvasCopy = {
  zh: {
    layout: '布局', tree: '自动树', mindMap: '双向思维导图', horizontal: '单向横排',
    vertical: '单向竖排', free: '自由画布', timeline: '时间线', grouping: '聚合',
    none: '不聚合', type: '类型', date: '日期', tag: '标签', version: '版本', other: '未分组',
    tools: '画布工具', zoom: '画布缩放', zoomOut: '缩小', zoomIn: '放大', fit: '适应',
    focus: '聚焦选区', back: '退出聚焦', searchSubmit: '定位首个结果', localSearch: '在画布中查找', matches: '画布查找结果',
    noResults: '没有找到匹配节点', next: '下一批', previous: '上一批', available: '项',
    collapse: '折叠', expand: '展开', selectCount: '已选', find: '定位', layoutOptions: '布局设置',
    rearrange: '全局重排', rearrangeLocal: '局部重排', lock: '锁定位置', unlock: '解除位置锁定',
    undo: '撤销布局更改', redo: '重做布局更改', minimap: '小地图', close: '关闭',
    edit: '节点编辑模式', rename: '改名', preview: '预览', shortcuts: '画布快捷键', noDate: '无日期',
    saveError: '画布布局未能保存', retry: '重试',
    zoomCluster: '放大查看', moveTo: '居中到小地图所选位置',
  },
  en: {
    layout: 'Layout', tree: 'Automatic tree', mindMap: 'Two-sided mind map', horizontal: 'Horizontal',
    vertical: 'Vertical', free: 'Freeform', timeline: 'Timeline', grouping: 'Group by',
    none: 'Off', type: 'Type', date: 'Date', tag: 'Tag', version: 'Version', other: 'Ungrouped',
    tools: 'Canvas tools', zoom: 'Canvas zoom', zoomOut: 'Zoom out', zoomIn: 'Zoom in', fit: 'Fit',
    focus: 'Focus selection', back: 'Exit focus', searchSubmit: 'Locate first result', localSearch: 'Find on canvas', matches: 'Canvas search results',
    noResults: 'No matching nodes', next: 'Next batch', previous: 'Previous batch', available: 'items',
    collapse: 'Collapse', expand: 'Expand', selectCount: 'Selected', find: 'Locate', layoutOptions: 'Layout settings',
    rearrange: 'Rearrange all', rearrangeLocal: 'Rearrange selection', lock: 'Lock position', unlock: 'Unlock position',
    undo: 'Undo layout change', redo: 'Redo layout change', minimap: 'Minimap', close: 'Close',
    edit: 'Node editing mode', rename: 'Rename', preview: 'Preview', shortcuts: 'Canvas shortcuts', noDate: 'Undated',
    saveError: 'Canvas layout could not be saved', retry: 'Retry',
    zoomCluster: 'Zoom to reveal', moveTo: 'Center on minimap selection',
  },
} satisfies Record<Language, Record<string, string>>

export type CanvasCopy = typeof canvasCopy[Language]
