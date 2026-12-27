export function wordError(code: string, zh: boolean) {
  const t = (cn: string, en: string) => (zh ? cn : en)
  switch (code) {
    case 'BAD_FILE':
      return t('请选择非空的 .docx 文件。', 'Choose a nonempty .docx file.')
    case 'TEMPLATE_BUSY':
      return t('模板处理繁忙，请稍后再试。', 'Template processing is busy. Try again shortly.')
    case 'TEMPLATE_ENGINE_UNAVAILABLE':
      return t(
        '本地模板组件不可用，请检查安装后重试。',
        'The local template component is unavailable. Check the installation and try again.',
      )
    case 'TEMPLATE_TOO_LARGE':
      return t(
        '模板或填充内容超出处理上限，请精简后重试。',
        'The template or fields exceed processing limits. Reduce the content and try again.',
      )
    case 'BAD_DESTINATION':
      return t(
        '请使用有效文件名并以 .docx 结尾，重新预览后另存。',
        'Use a valid filename ending in .docx, then preview and save again.',
      )
    case 'AMBIGUOUS':
      return t(
        '无法唯一确定项目，请核对项目后再试。',
        'Cannot identify this project uniquely. Check the project and try again.',
      )
    case 'ACCESS_DENIED':
      return t(
        '无法访问该位置，请确认权限或改选目录。',
        'Cannot access this location. Check permissions or choose another folder.',
      )
    case 'FILE_TOO_LARGE':
      return t('模板大小上限为 8 MiB。', 'The template size limit is 8 MiB.')
    case 'READ_FAILED':
      return t('无法读取模板，请重新选择。', 'Cannot read the template. Choose it again.')
    case 'UNSAFE_TEMPLATE':
      return t(
        '模板未通过安全检查。请检查宏或外链、原文中的敏感信息、内部批注、未启用的页眉页脚及图片元数据。允许填入敏感字段不会解除限制。',
        'Template blocked. Check macros or external links, sensitive text, comments, inactive headers or footers, and image metadata. Allowing sensitive fields does not bypass these checks.',
      )
    case 'INVALID_TEMPLATE':
      return t(
        '无法解析此模板，请选择有效的 DOCX 文档。',
        'Cannot read this template. Choose a valid DOCX document.',
      )
    case 'INVALID_INPUT':
      return t('请检查模板和字段映射后再预览。', 'Check the template and mappings before previewing.')
    case 'INVALID_PREVIEW':
      return t('无法核实填充内容，请重新预览。', 'The contents could not be verified. Preview again.')
    case 'CANCELLED':
      return t('已取消另存，可重新选择保存位置。', 'Save cancelled. You can choose another destination.')
    case 'TARGET_EXISTS':
      return t(
        '同名文件已存在，请另选文件名或位置。',
        'That file already exists. Choose a different name or location.',
      )
    case 'STALE_REVISION':
    case 'NOT_FOUND':
      return t(
        '项目已变化，请刷新工作台后重新预览。',
        'The project changed. Refresh the workspace and preview again.',
      )
    case 'STALE_SESSION':
      return t('会话已结束，请重新打开工作空间。', 'Session expired. Reopen this space.')
    case 'READ_ONLY':
      return t('只读模式可核对内容，无法另存。', 'Read-only mode allows preview only.')
    case 'TEMPLATE_EXPORT_INCOMPLETE':
      return t(
        '另存结果未能确认。请先核对目标目录，未自动重试。',
        'Save could not be confirmed. Check the destination before trying again.',
      )
    default:
      return t('无法完成操作，请核对模板和目标位置后再试。', 'Check the template and destination, then try again.')
  }
}
export function wordWarnings(codes: string[], zh: boolean) {
  const t = (cn: string, en: string) => (zh ? cn : en)
  const result = [
    t(
      '另存时将移除文档属性和缩略图。分享前请核对模板原有文字、嵌入图片和填入的内容。',
      'Saving removes document properties and thumbnails. Review the original text, embedded images and filled values before sharing.',
    ),
  ]
  for (const code of codes) {
    if (code === 'TEMPLATE_CONTENT_UNCHECKED') continue
    if (code.includes('EXTERNAL'))
      result.push(
        t(
          '模板包含外部引用，未加载外部内容。',
          'The template contains external references. No external content was loaded.',
        ),
      )
    else
      result.push(
        t(
          '模板还有未核实的内容，请核对另存后的文档。',
          'Some template content could not be verified. Review the saved document.',
        ),
      )
  }
  return [...new Set(result)]
}
