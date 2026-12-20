import { expect, it } from 'vitest'
import { handshake } from './host'

it('rejects incompatible hosts before enabling actions', async () => {
  await expect(handshake(async () => ({ protocol: 2, version: '1', capabilities: [] }))).rejects.toThrow('INCOMPATIBLE_HOST')
})

it('requests the shared protocol and accepts only a structured response', async () => {
  const expected = { protocol: 1, version: '0.1.0-alpha.1', capabilities: ['sample'] }
  const host = await handshake(async (name, args) => {
    expect([name, args]).toEqual(['handshake', { protocol: 1 }])
    return expected
  })
  expect(host).toEqual(expected)
  await expect(handshake(async () => ({ ...expected, capabilities: [0] }))).rejects.toThrow('INCOMPATIBLE_HOST')
})

it('normalizes structured native errors without forwarding private details', async () => {
  await expect(handshake(async () => { throw { code: 'INCOMPATIBLE_HOST' } }))
    .rejects.toThrow('INCOMPATIBLE_HOST')
  await expect(handshake(async () => { throw new Error('/private/example') }))
    .rejects.toThrow('HOST_UNAVAILABLE')
})
