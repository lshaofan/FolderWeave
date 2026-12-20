import { invoke } from '@tauri-apps/api/core'

export type Host = {
  protocol: 1
  version: string
  capabilities: string[]
}

type Transport = (name: string, args: { protocol: number }) => Promise<unknown>

export async function handshake(send: Transport = invoke): Promise<Host> {
  let reply: unknown
  try {
    reply = await send('handshake', { protocol: 1 })
  } catch (error) {
    const incompatible = error && typeof error === 'object' &&
      'code' in error && error.code === 'INCOMPATIBLE_HOST'
    throw new Error(incompatible ? 'INCOMPATIBLE_HOST' : 'HOST_UNAVAILABLE')
  }
  if (!isHost(reply)) throw new Error('INCOMPATIBLE_HOST')
  return reply
}

function isHost(reply: unknown): reply is Host {
  if (!reply || typeof reply !== 'object') return false
  return 'protocol' in reply && reply.protocol === 1 &&
    'version' in reply && typeof reply.version === 'string' && reply.version.length > 0 &&
    'capabilities' in reply && Array.isArray(reply.capabilities) &&
    reply.capabilities.every(value => typeof value === 'string')
}
