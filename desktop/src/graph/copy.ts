import type { GraphNode } from '../bridge/graph'

export const graphCopy = {
  zh: {
    project: '项目', folder: '文件夹', file: '文件', fileReference: '文件引用', folderReference: '文件夹引用',
    versionGroup: '版本组', topic: '主题', text: '文本', note: '便笺', image: '图片', video: '视频', audio: '音频',
    webLink: '网页链接', todo: '待办', knowledge: '知识库', library: '资料库', excerpt: '来源截取',
    canvasReference: '画布引用', group: '分组容器', smartNode: '智能文件夹',
    hierarchy: '实体层级', reference: '逻辑引用', custom: '自定义关系',
    loading: '正在读取画布…', empty: '画布为空', readOnly: '画布为只读', readError: '无法读取画布。',
    obscured: '返回窗口后重新读取画布。', savedRefreshError: '画布已保存，但刷新失败。',
    saveError: '未能保存画布。', stale: '画布已变更，请重新读取后确认编辑。', reload: '重新读取',
    sessionExpired: '当前工作空间授权已失效。', pageExpired: '目录授权已变化，请刷新目录。',
    sourceChanged: '来源已变化或无法访问，请重新选择。', limit: '已达到画布容量上限。',
    invalid: '当前编辑无法保存，请检查节点或关系。',
    addNode: '添加节点', type: '节点类型', name: '名称', add: '添加', cancel: '取消',
    nameError: '请输入 1 至 200 个字符，且不含控制字符。', saving: '正在保存…',
    source: '来源目录', target: '引用目标', chooseTarget: '选择目标', placeholder: '主体尚未接入',
    unavailable: '来源不可用', loadingTargets: '正在读取目标…', noTargets: '这个目录没有该类型的目标。',
    targetsError: '无法读取目标。', retry: '重试', filterTargets: '筛选目标', noMatches: '没有符合筛选的目标。',
    previousPage: '上一页', nextPage: '下一页',
    details: '节点详情', locateSource: '定位来源', locateOnCanvas: '在画布中定位',
    openInbox: '打开收集箱',
    locating: '正在定位…', locateError: '无法定位来源。', removeNode: '移除节点', removeLink: '移除引用',
    addRelation: '添加关系', relations: '关系', relationKind: '关系类型', from: '起点', to: '终点',
    chooseNode: '选择节点', removeRelation: '移除关系', canvas: '画布内容',
  },
  en: {
    project: 'Project', folder: 'Folder', file: 'File', fileReference: 'File reference', folderReference: 'Folder reference',
    versionGroup: 'Version group', topic: 'Topic', text: 'Text', note: 'Note', image: 'Image', video: 'Video', audio: 'Audio',
    webLink: 'Web link', todo: 'To-do', knowledge: 'Knowledge base', library: 'Library', excerpt: 'Excerpt',
    canvasReference: 'Canvas reference', group: 'Group', smartNode: 'Smart folder',
    hierarchy: 'Hierarchy', reference: 'Reference', custom: 'Custom relation',
    loading: 'Loading canvas…', empty: 'Canvas is empty', readOnly: 'Canvas is read-only', readError: 'Could not load the canvas.',
    obscured: 'Focus this window to reload the canvas.', savedRefreshError: 'Canvas saved, but it could not be refreshed.',
    saveError: 'Could not save the canvas.', stale: 'The canvas changed. Reload it and review your edit.', reload: 'Reload',
    sessionExpired: 'Workspace access has expired.', pageExpired: 'Folder access changed. Refresh the folder.',
    sourceChanged: 'The source changed or is unavailable. Select the target again.', limit: 'The canvas reached its capacity.',
    invalid: 'This edit could not be saved. Check the selected nodes or relation.',
    addNode: 'Add node', type: 'Node type', name: 'Name', add: 'Add', cancel: 'Cancel',
    nameError: 'Enter 1 to 200 characters without control characters.', saving: 'Saving…',
    source: 'Source folder', target: 'Reference target', chooseTarget: 'Select a target', placeholder: 'Source not yet connected',
    unavailable: 'Source unavailable', loadingTargets: 'Loading targets…', noTargets: 'This folder has no targets of this type.',
    targetsError: 'Could not load targets.', retry: 'Retry', filterTargets: 'Filter targets', noMatches: 'No matching targets.',
    previousPage: 'Previous page', nextPage: 'Next page',
    details: 'Node details', locateSource: 'Locate source', locateOnCanvas: 'Locate on canvas',
    openInbox: 'Open inbox',
    locating: 'Locating…', locateError: 'Could not locate the source.', removeNode: 'Remove node', removeLink: 'Remove reference',
    addRelation: 'Add relation', relations: 'Relations', relationKind: 'Relation type', from: 'From', to: 'To',
    chooseNode: 'Choose a node', removeRelation: 'Remove relation', canvas: 'Canvas contents',
  },
}
export type GraphCopy = typeof graphCopy.zh

export function nodeName(node: GraphNode, t: GraphCopy) {
  return node.state === 'ready' ? node.label ?? t[node.kind] : t[node.kind]
}
