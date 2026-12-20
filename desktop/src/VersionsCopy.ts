export const versionsCopy = {
  zh: {
    title: '版本组', back: '返回目录', listBack: '返回版本组', discard: '放弃更改并返回',
    reload: '刷新版本组', loading: '正在读取版本组…', failed: '无法读取版本组，请刷新。',
    saved: '已保存版本组', saving: '正在保存…', readonly: '当前只能查看版本组。',
    changed: '版本组或文件已变化。请刷新后重新选择。', rejected: '无法保存，请核对名称及所选文件。',
    operationConflict: '操作编号冲突。请刷新后重新选择。',
    limit: '版本组已达存储上限。', empty: '暂无版本组',
    create: '新建版本组', saveCreate: '创建版本组', name: '版本组名称',
    nameError: '请输入 1 至 80 个字符的版本组名称。', needsTwo: '请选择至少两个文件。',
    files: '可选文件', search: '查找文件', noFiles: '没有可选文件', noMatches: '没有匹配的文件',
    selected: (count: string) => `已选 ${count} 项`, count: (count: string) => `${count} 个成员`,
    record: (id: string) => `记录 ${id}`, final: '定稿', noFinal: '未指定定稿', missingFinal: '定稿缺失', missing: '失联',
    suggestions: '建议组版', reviewSuggestion: '核对建议',
    members: '版本成员', add: '追加成员', saveMembers: '保存成员', setFinal: '设为定稿', clearFinal: '取消定稿',
    remove: '移出版本组', history: '定稿历史',
    previous: '上一页', next: '下一页',
  },
  en: {
    title: 'Version groups', back: 'Back to catalog', listBack: 'Back to version groups', discard: 'Discard changes and go back',
    reload: 'Refresh version groups', loading: 'Loading version groups…', failed: 'Couldn’t read version groups. Refresh and try again.',
    saved: 'Version group saved', saving: 'Saving…', readonly: 'Version groups are read only.',
    changed: 'A version group or file changed. Refresh and review your selection.', rejected: 'Couldn’t save. Check the name and selected files.',
    operationConflict: 'The operation ID conflicts with an earlier request. Refresh and review your selection.',
    limit: 'Version groups reached the storage limit.', empty: 'No version groups yet',
    create: 'New version group', saveCreate: 'Create version group', name: 'Version group name',
    nameError: 'Enter a name between 1 and 80 characters.', needsTwo: 'Select at least two files.',
    files: 'Available files', search: 'Find a file', noFiles: 'No files available', noMatches: 'No matching files',
    selected: (count: string) => `${count} selected`, count: (count: string) => count === '1' ? '1 member' : `${count} members`,
    record: (id: string) => `Record ${id}`, final: 'Final', noFinal: 'No final selected', missingFinal: 'Final missing', missing: 'Missing',
    suggestions: 'Suggested groups', reviewSuggestion: 'Review suggestion',
    members: 'Version members', add: 'Add members', saveMembers: 'Save members', setFinal: 'Set as final', clearFinal: 'Clear final',
    remove: 'Remove from group', history: 'Final history',
    previous: 'Previous page', next: 'Next page',
  },
}

export type VersionsLanguage = keyof typeof versionsCopy
export type VersionsWords = (typeof versionsCopy)[VersionsLanguage]
