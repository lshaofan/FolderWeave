export const inspectorCopy = {
  zh: {
    details: '条目详情', properties: '属性', attachments: '附件', tags: '标签', backlinks: '反向引用',
    preview: '预览', pin: '固定条目', unpin: '取消固定条目', close: '关闭详情', back: '返回目录',
    resize: '调整详情宽度', sections: '详情选项', state: '状态', tree: '在文件树中定位',
    collect: '加入收集箱', locked: '当前无法读取此条目的详情。',
    noAttachments: '没有附件', noBacklinks: '没有反向引用', noTags: '没有标签', noPreview: '缩略图不可用',
    loading: '正在读取…', failed: '读取失败，请重试', truncated: '仅显示部分结果',
    project: '项目', space: '空间',
  },
  en: {
    details: 'Entry details', properties: 'Properties', attachments: 'Attachments', tags: 'Tags', backlinks: 'Backlinks',
    preview: 'Preview', pin: 'Pin entry', unpin: 'Unpin entry', close: 'Close details', back: 'Back to directory',
    resize: 'Resize details', sections: 'Detail sections', state: 'Status', tree: 'Locate in file tree',
    collect: 'Add to inbox', locked: 'Details for this entry are unavailable.',
    noAttachments: 'No attachments', noBacklinks: 'No backlinks', noTags: 'No tags', noPreview: 'Thumbnail unavailable',
    loading: 'Loading…', failed: 'Could not load. Try again.', truncated: 'Showing partial results',
    project: 'Project', space: 'Space',
  },
}

export type InspectorCopy = typeof inspectorCopy[keyof typeof inspectorCopy]
