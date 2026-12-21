import { invoke } from '@tauri-apps/api/core'

export type UpgradePlan = {
  version: 1
  projectId: string
  currentVersion: number
  targetVersion: number
  needsUpgrade: boolean
  canUpgrade: boolean
  newerUnsupported: boolean
  steps: string[]
  requiredBytes: number
  availableBytes: number
  autoBackupEnabled: boolean
}

export type UpgradeApplyResult = UpgradePlan & {
  fromVersion?: number
  recoveryKept?: boolean
}

const version = 1

function assertVersion<T extends { version?: unknown }>(reply: T | null | undefined): T {
  if (reply?.version !== version) throw { code: 'UNSUPPORTED_VERSION' }
  return reply
}

export async function readUpgradePlan(session: string, cursor: string): Promise<UpgradePlan> {
  const plan = await invoke<UpgradePlan>('upgrade_plan', { version, session, cursor })
  return assertVersion(plan)
}

export async function applyProjectUpgrade(
  session: string,
  cursor: string,
  expectedVersion: number,
): Promise<UpgradeApplyResult> {
  const result = await invoke<UpgradeApplyResult>('upgrade_apply', {
    version,
    session,
    cursor,
    expectedVersion,
  })
  return assertVersion(result)
}
