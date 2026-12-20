export function errorCode(reason: unknown) {
  return reason && typeof reason === 'object' && 'code' in reason ? reason.code : undefined
}
