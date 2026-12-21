//! H02 本地加密与应用锁 + H03 全部派生内容锁定（Q8、Q123）。
//!
//! 基于已锁定的 `sha2::Sha256`、`uuid` 与 `base64` 实现纯 Rust 密码原语：
//! - 常量时间比较与显式内存零化；
//! - RFC 2104 HMAC-SHA256 与 RFC 2898 PBKDF2-HMAC-SHA256；
//! - Encrypt-then-MAC（SHA-256 CTR 流密码 + HMAC-SHA256 认证标签，解密前严格先验签）；
//! - 双密钥信封（系统凭据 KEK + 离线恢复密钥 KEK 分别封装 32 字节 DEK），严禁在线找回，绝不修改原件；
//! - 单调会话纪元（`session_epoch`）派生内容锁定守卫，覆盖附件、快照、全文索引、预览缓存、临时输出与任务句柄六大面。

use base64::prelude::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt, fs,
    io::{self, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::atomic::{compiler_fence, AtomicU64, Ordering},
};
use uuid::Uuid;

pub const CRYPTO_FORMAT_VERSION: u32 = 1;
pub const CIPHER_ALGORITHM: &str = "sha256-ctr-hmac-sha256";
pub const WRONG_KEY_ACTION_REJECT_NO_LEAK: &str = "reject_no_leak";
pub const DEFAULT_KDF_ROUNDS: u32 = 10_000;
pub const DEFAULT_IDLE_TIMEOUT_SECONDS: u64 = 300;

const ETM_DOMAIN_HEADER: &[u8] = b"FW-ETM-SHA256-V1";
const ENC_SUBKEY_LABEL: &[u8] = b"folderweave-enc-v1";
const MAC_SUBKEY_LABEL: &[u8] = b"folderweave-mac-v1";
const CTR_BLOCK_LABEL: &[u8] = b"folderweave-ctr-v1";
const DEK_ID_LABEL: &[u8] = b"folderweave-dek-id-v1";
const RECOVERY_ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const NONCE_LEN: usize = 16;
const SALT_LEN: usize = 16;
const KEY_LEN: usize = 32;
const TAG_LEN: usize = 32;

static ENTROPY_COUNTER: AtomicU64 = AtomicU64::new(1);

/// 加密与保险库操作错误码（与前端及 IPC 契约对齐）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "code", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CryptoError {
    InvalidInput,
    InvalidKey,
    AuthenticationFailed,
    CorruptedEnvelope,
    NewerFormat,
    PolicyViolation,
    OnlineRecoveryUnsupported,
    OriginalFileModificationForbidden,
    Locked,
    StaleEpoch,
    ReauthRequired,
    TempLeakDetected,
    IoError,
}

impl fmt::Display for CryptoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let msg = match self {
            Self::InvalidInput => "无效的加密输入参数",
            Self::InvalidKey => "凭据或恢复密钥无效",
            Self::AuthenticationFailed => "密文认证失败或密钥错误",
            Self::CorruptedEnvelope => "加密信封损坏或格式非法",
            Self::NewerFormat => "加密格式版本高于当前客户端支持范围",
            Self::PolicyViolation => "违反本地保密安全红线策略",
            Self::OnlineRecoveryUnsupported => "本地加密不支持在线找回密钥",
            Self::OriginalFileModificationForbidden => "加密不得修改用户原始文件",
            Self::Locked => "当前处于锁定状态，拒绝访问",
            Self::StaleEpoch => "请求或异步响应携带过期会话纪元，已拦截",
            Self::ReauthRequired => "解锁必须经过显式重新授权",
            Self::TempLeakDetected => "检测到锁定期间残留的明文临时文件",
            Self::IoError => "加密相关底层 I/O 操作失败",
        };
        f.write_str(msg)
    }
}

impl std::error::Error for CryptoError {}

/// H03 派生内容锁定守卫错误码。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "code", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LockError {
    Locked,
    StaleEpoch,
    ReauthRequired,
    InvalidCredential,
    TempLeakDetected,
    OnlineRecoveryUnsupported,
    InvalidState,
}

impl fmt::Display for LockError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let msg = match self {
            Self::Locked => "应用或保险库已锁定，禁止访问派生内容",
            Self::StaleEpoch => "会话纪元已过期，拒绝旧窗口或迟到响应",
            Self::ReauthRequired => "解锁需要显式重新授权",
            Self::InvalidCredential => "解锁凭据或离线恢复密钥错误",
            Self::TempLeakDetected => "锁定后仍存在未清理的明文临时文件",
            Self::OnlineRecoveryUnsupported => "不支持在线找回凭据",
            Self::InvalidState => "锁定守卫状态异常",
        };
        f.write_str(msg)
    }
}

impl std::error::Error for LockError {}

impl From<LockError> for CryptoError {
    fn from(err: LockError) -> Self {
        match err {
            LockError::Locked => Self::Locked,
            LockError::StaleEpoch => Self::StaleEpoch,
            LockError::ReauthRequired => Self::ReauthRequired,
            LockError::InvalidCredential => Self::InvalidKey,
            LockError::TempLeakDetected => Self::TempLeakDetected,
            LockError::OnlineRecoveryUnsupported => Self::OnlineRecoveryUnsupported,
            LockError::InvalidState => Self::PolicyViolation,
        }
    }
}

/// 自动锁定触发器（与 `delivery-crypto-v1.json` 严格对齐）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutoLockTrigger {
    Manual,
    Idle,
    ScreenLock,
}

/// H03 锁定必须覆盖的六大派生内容面（与 `delivery-crypto-v1.json` 严格对齐）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DerivedSurface {
    Attachments,
    Snapshots,
    FulltextIndex,
    PreviewCache,
    TempOutputs,
    TaskHandles,
}

impl DerivedSurface {
    pub const ALL: [Self; 6] = [
        Self::Attachments,
        Self::Snapshots,
        Self::FulltextIndex,
        Self::PreviewCache,
        Self::TempOutputs,
        Self::TaskHandles,
    ];
}

/// 保护作用域：工作空间级或独立项目级。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProtectionScope {
    Workspace,
    Project,
}

/// 密钥槽类型：系统凭据或离线恢复密钥。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeySlotKind {
    OsCredential,
    RecoveryKey,
}

/// 加密写入目标类型，用于硬性阻止误加密用户原件。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProtectedTarget {
    ProjectManifest,
    ProjectDatabase,
    Attachment,
    Snapshot,
    FulltextIndex,
    PreviewCache,
    BackupPayload,
    UserOriginalFile,
}

/// 本地加密与应用锁默认配置。
/// 默认不加密、不开启应用锁；`online_recovery_supported` 与 `modifies_originals` 永久为 `false`。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EncryptionConfig {
    pub version: u32,
    pub encryption_enabled: bool,
    pub app_lock_enabled: bool,
    pub triggers: Vec<AutoLockTrigger>,
    pub idle_timeout_seconds: u64,
    pub online_recovery_supported: bool,
    pub modifies_originals: bool,
    pub wrong_key_action: String,
    pub derived_surfaces_covered: Vec<DerivedSurface>,
    pub stale_response_blocked_when_locked: bool,
    pub reauth_required_on_unlock: bool,
}

impl Default for EncryptionConfig {
    fn default() -> Self {
        Self {
            version: CRYPTO_FORMAT_VERSION,
            encryption_enabled: false,
            app_lock_enabled: false,
            triggers: vec![
                AutoLockTrigger::Manual,
                AutoLockTrigger::Idle,
                AutoLockTrigger::ScreenLock,
            ],
            idle_timeout_seconds: DEFAULT_IDLE_TIMEOUT_SECONDS,
            online_recovery_supported: false,
            modifies_originals: false,
            wrong_key_action: WRONG_KEY_ACTION_REJECT_NO_LEAK.to_owned(),
            derived_surfaces_covered: DerivedSurface::ALL.to_vec(),
            stale_response_blocked_when_locked: true,
            reauth_required_on_unlock: true,
        }
    }
}

#[derive(Deserialize)]
struct VersionHeader {
    version: u32,
}

impl EncryptionConfig {
    /// 校验配置版本与安全红线：禁止开启在线找回、禁止修改原件、禁止放宽锁定或重授权要求。
    pub fn validate(&self) -> Result<(), CryptoError> {
        if self.version > CRYPTO_FORMAT_VERSION {
            return Err(CryptoError::NewerFormat);
        }
        if self.version != CRYPTO_FORMAT_VERSION
            || self.online_recovery_supported
            || self.modifies_originals
            || self.wrong_key_action != WRONG_KEY_ACTION_REJECT_NO_LEAK
            || !self.stale_response_blocked_when_locked
            || !self.reauth_required_on_unlock
            || self.idle_timeout_seconds == 0
        {
            return Err(CryptoError::PolicyViolation);
        }
        for surface in DerivedSurface::ALL {
            if !self.derived_surfaces_covered.contains(&surface) {
                return Err(CryptoError::PolicyViolation);
            }
        }
        Ok(())
    }

    pub fn parse_json(raw: &str) -> Result<Self, CryptoError> {
        let header: VersionHeader =
            serde_json::from_str(raw).map_err(|_| CryptoError::CorruptedEnvelope)?;
        if header.version > CRYPTO_FORMAT_VERSION {
            return Err(CryptoError::NewerFormat);
        }
        let cfg: Self = serde_json::from_str(raw).map_err(|_| CryptoError::CorruptedEnvelope)?;
        cfg.validate()?;
        Ok(cfg)
    }
}

/// 常量时间字节切片比对：避免针对 MAC 标签或摘要的时序侧信道。
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff: u8 = 0;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    std::hint::black_box(diff) == 0
}

/// 易失写零化字节缓冲区并插入编译器内存屏障，防止优化消除敏感数据擦除。
pub fn zeroize_bytes(buf: &mut [u8]) {
    for byte in buf.iter_mut() {
        // SAFETY: `byte` 为有效且独占的可写引用。
        unsafe {
            std::ptr::write_volatile(byte, 0);
        }
    }
    compiler_fence(Ordering::SeqCst);
}

/// 32 字节对称密钥句柄：禁止 `Copy`/`Serialize`，释放时自动零化，`Debug` 脱敏输出。
pub struct SecretKey {
    bytes: [u8; KEY_LEN],
}

impl SecretKey {
    pub fn from_bytes(bytes: [u8; KEY_LEN]) -> Self {
        Self { bytes }
    }

    pub fn generate() -> Self {
        Self {
            bytes: random_bytes_32(b"folderweave-secret-key-v1"),
        }
    }

    pub(crate) fn as_bytes(&self) -> &[u8; KEY_LEN] {
        &self.bytes
    }

    /// 导出供同一进程内合法上下文复制的副本（调用方负责同样在锁定时丢弃）。
    pub fn clone_key(&self) -> Self {
        Self { bytes: self.bytes }
    }
}

impl Drop for SecretKey {
    fn drop(&mut self) {
        zeroize_bytes(&mut self.bytes);
    }
}

impl fmt::Debug for SecretKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretKey([REDACTED])")
    }
}

/// 使用 3 个操作系统 CSPRNG 驱动的 UUIDv4（共 366 bit 随机熵）+ 单调计数器 + 域标签经 SHA-256 萃取 32 字节均匀随机字节。
pub fn random_bytes_32(domain: &[u8]) -> [u8; 32] {
    let seq = ENTROPY_COUNTER.fetch_add(1, Ordering::Relaxed);
    let u1 = Uuid::new_v4();
    let u2 = Uuid::new_v4();
    let u3 = Uuid::new_v4();
    let mut hasher = Sha256::new();
    hasher.update(domain);
    hasher.update(seq.to_be_bytes());
    hasher.update(u1.as_bytes());
    hasher.update(u2.as_bytes());
    hasher.update(u3.as_bytes());
    hasher.finalize().into()
}

pub fn random_bytes_16(domain: &[u8]) -> [u8; 16] {
    let full = random_bytes_32(domain);
    let mut out = [0u8; 16];
    out.copy_from_slice(&full[..16]);
    out
}

/// 标准 RFC 2104 HMAC-SHA256，返回前擦除内部密钥块与填充缓冲。
pub fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    const BLOCK_SIZE: usize = 64;
    let mut key_block = [0u8; BLOCK_SIZE];
    if key.len() > BLOCK_SIZE {
        let digest: [u8; 32] = Sha256::digest(key).into();
        key_block[..32].copy_from_slice(&digest);
    } else {
        key_block[..key.len()].copy_from_slice(key);
    }

    let mut ipad = [0x36u8; BLOCK_SIZE];
    let mut opad = [0x5cu8; BLOCK_SIZE];
    for i in 0..BLOCK_SIZE {
        ipad[i] ^= key_block[i];
        opad[i] ^= key_block[i];
    }

    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(data);
    let mut inner_hash: [u8; 32] = inner.finalize().into();

    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner_hash);
    let mac: [u8; 32] = outer.finalize().into();

    zeroize_bytes(&mut key_block);
    zeroize_bytes(&mut ipad);
    zeroize_bytes(&mut opad);
    zeroize_bytes(&mut inner_hash);
    mac
}

/// 标准 RFC 2898 PBKDF2-HMAC-SHA256 密钥派生函数。
pub fn pbkdf2_hmac_sha256(
    password: &[u8],
    salt: &[u8],
    rounds: u32,
    dk_len: usize,
) -> Result<Vec<u8>, CryptoError> {
    if rounds == 0 || dk_len == 0 || salt.is_empty() {
        return Err(CryptoError::InvalidInput);
    }
    let blocks = dk_len.div_ceil(32);
    if blocks > u32::MAX as usize {
        return Err(CryptoError::InvalidInput);
    }

    let mut derived = Vec::with_capacity(blocks * 32);
    let mut salt_block = Vec::with_capacity(salt.len() + 4);
    for block_idx in 1..=(blocks as u32) {
        salt_block.clear();
        salt_block.extend_from_slice(salt);
        salt_block.extend_from_slice(&block_idx.to_be_bytes());

        let mut u = hmac_sha256(password, &salt_block);
        let mut t = u;
        for _ in 1..rounds {
            u = hmac_sha256(password, &u);
            for (dst, &src) in t.iter_mut().zip(u.iter()) {
                *dst ^= src;
            }
        }
        derived.extend_from_slice(&t);
        zeroize_bytes(&mut u);
        zeroize_bytes(&mut t);
    }
    zeroize_bytes(&mut salt_block);
    derived.truncate(dk_len);
    Ok(derived)
}

/// 从口令与盐派生 32 字节 `SecretKey`。
pub fn derive_key_32(password: &[u8], salt: &[u8], rounds: u32) -> Result<SecretKey, CryptoError> {
    if password.is_empty() {
        return Err(CryptoError::InvalidKey);
    }
    let mut raw = pbkdf2_hmac_sha256(password, salt, rounds, KEY_LEN)?;
    let mut arr = [0u8; KEY_LEN];
    arr.copy_from_slice(&raw);
    zeroize_bytes(&mut raw);
    Ok(SecretKey::from_bytes(arr))
}

/// 生成人类可读的离线恢复密钥（160 bit 随机熵，Crockford Base32 编码，8 组 × 4 字符）。
pub fn generate_recovery_key() -> String {
    let entropy = random_bytes_32(b"folderweave-recovery-key-v1");
    let raw = &entropy[..20]; // 160 bits -> 32 Base32 chars
    let mut chars = String::with_capacity(39);
    let mut bit_buf: u32 = 0;
    let mut bits_left: u8 = 0;
    let mut emitted = 0usize;

    for &byte in raw {
        bit_buf = (bit_buf << 8) | u32::from(byte);
        bits_left += 8;
        while bits_left >= 5 {
            bits_left -= 5;
            let idx = ((bit_buf >> bits_left) & 0x1f) as usize;
            if emitted > 0 && emitted.is_multiple_of(4) {
                chars.push('-');
            }
            chars.push(RECOVERY_ALPHABET[idx] as char);
            emitted += 1;
        }
    }
    chars
}

/// 规范化用户输入的离线恢复密钥（去空白、去连字符、转大写并校验 Crockford Base32 字符集）。
pub fn normalize_recovery_key(input: &str) -> Result<String, CryptoError> {
    let normalized: String = input
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .map(|c| c.to_ascii_uppercase())
        .collect();
    if normalized.len() != 32 || !normalized.bytes().all(|b| RECOVERY_ALPHABET.contains(&b)) {
        return Err(CryptoError::InvalidKey);
    }
    Ok(normalized)
}

/// 认证加密信封（Encrypt-then-MAC：SHA-256 CTR + HMAC-SHA256）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EncryptedEnvelope {
    pub version: u32,
    pub algorithm: String,
    pub nonce_b64: String,
    pub ciphertext_b64: String,
    pub tag_b64: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aad: Option<String>,
}

fn derive_subkeys(master: &SecretKey) -> ([u8; 32], [u8; 32]) {
    let enc_key = hmac_sha256(master.as_bytes(), ENC_SUBKEY_LABEL);
    let mac_key = hmac_sha256(master.as_bytes(), MAC_SUBKEY_LABEL);
    (enc_key, mac_key)
}

fn apply_sha256_ctr_keystream(enc_key: &[u8; 32], nonce: &[u8; NONCE_LEN], data: &mut [u8]) {
    let mut counter: u64 = 0;
    let mut offset = 0usize;
    while offset < data.len() {
        let mut hasher = Sha256::new();
        hasher.update(enc_key);
        hasher.update(nonce);
        hasher.update(CTR_BLOCK_LABEL);
        hasher.update(counter.to_be_bytes());
        let mut block: [u8; 32] = hasher.finalize().into();

        let take = (data.len() - offset).min(32);
        for i in 0..take {
            data[offset + i] ^= block[i];
        }
        zeroize_bytes(&mut block);
        offset += take;
        counter = counter.wrapping_add(1);
    }
}

fn compute_envelope_tag(
    mac_key: &[u8; 32],
    version: u32,
    aad: Option<&str>,
    nonce: &[u8; NONCE_LEN],
    ciphertext: &[u8],
) -> [u8; TAG_LEN] {
    let aad_bytes = aad.unwrap_or_default().as_bytes();
    let mut mac_input = Vec::with_capacity(
        ETM_DOMAIN_HEADER.len() + 4 + 8 + aad_bytes.len() + NONCE_LEN + 8 + ciphertext.len(),
    );
    mac_input.extend_from_slice(ETM_DOMAIN_HEADER);
    mac_input.extend_from_slice(&version.to_be_bytes());
    mac_input.extend_from_slice(&(aad_bytes.len() as u64).to_be_bytes());
    mac_input.extend_from_slice(aad_bytes);
    mac_input.extend_from_slice(nonce);
    mac_input.extend_from_slice(&(ciphertext.len() as u64).to_be_bytes());
    mac_input.extend_from_slice(ciphertext);
    hmac_sha256(mac_key, &mac_input)
}

/// 使用 32 字节对称密钥执行 Encrypt-then-MAC 认证加密，每次自动生成唯一 128-bit 随机 nonce。
pub fn encrypt_with_key(
    key: &SecretKey,
    plaintext: &[u8],
    aad: Option<&str>,
) -> Result<EncryptedEnvelope, CryptoError> {
    let nonce = random_bytes_16(b"folderweave-etm-nonce-v1");
    let (mut enc_key, mut mac_key) = derive_subkeys(key);

    let mut ciphertext = plaintext.to_vec();
    apply_sha256_ctr_keystream(&enc_key, &nonce, &mut ciphertext);
    let tag = compute_envelope_tag(&mac_key, CRYPTO_FORMAT_VERSION, aad, &nonce, &ciphertext);

    zeroize_bytes(&mut enc_key);
    zeroize_bytes(&mut mac_key);

    Ok(EncryptedEnvelope {
        version: CRYPTO_FORMAT_VERSION,
        algorithm: CIPHER_ALGORITHM.to_owned(),
        nonce_b64: BASE64_STANDARD.encode(nonce),
        ciphertext_b64: BASE64_STANDARD.encode(&ciphertext),
        tag_b64: BASE64_STANDARD.encode(tag),
        aad: aad.map(ToOwned::to_owned),
    })
}

/// 使用 32 字节对称密钥解密信封：严格在任何解密流异或之前先以常量时间校验 HMAC-SHA256 标签。
/// 若密钥错误、AAD 不一致或任何字节被篡改，零明文泄露并立即返回 `Err(CryptoError::AuthenticationFailed)`。
pub fn decrypt_with_key(
    key: &SecretKey,
    envelope: &EncryptedEnvelope,
    expected_aad: Option<&str>,
) -> Result<Vec<u8>, CryptoError> {
    if envelope.version > CRYPTO_FORMAT_VERSION {
        return Err(CryptoError::NewerFormat);
    }
    if envelope.version != CRYPTO_FORMAT_VERSION || envelope.algorithm != CIPHER_ALGORITHM {
        return Err(CryptoError::CorruptedEnvelope);
    }
    if envelope.aad.as_deref() != expected_aad {
        return Err(CryptoError::AuthenticationFailed);
    }

    let nonce_vec = BASE64_STANDARD
        .decode(&envelope.nonce_b64)
        .map_err(|_| CryptoError::CorruptedEnvelope)?;
    let nonce: [u8; NONCE_LEN] = nonce_vec
        .try_into()
        .map_err(|_| CryptoError::CorruptedEnvelope)?;

    let tag_vec = BASE64_STANDARD
        .decode(&envelope.tag_b64)
        .map_err(|_| CryptoError::CorruptedEnvelope)?;
    let tag: [u8; TAG_LEN] = tag_vec
        .try_into()
        .map_err(|_| CryptoError::CorruptedEnvelope)?;

    let mut buffer = BASE64_STANDARD
        .decode(&envelope.ciphertext_b64)
        .map_err(|_| CryptoError::CorruptedEnvelope)?;

    let (mut enc_key, mut mac_key) = derive_subkeys(key);
    let expected_tag = compute_envelope_tag(
        &mac_key,
        envelope.version,
        envelope.aad.as_deref(),
        &nonce,
        &buffer,
    );

    if !constant_time_eq(&expected_tag, &tag) {
        zeroize_bytes(&mut enc_key);
        zeroize_bytes(&mut mac_key);
        return Err(CryptoError::AuthenticationFailed);
    }

    apply_sha256_ctr_keystream(&enc_key, &nonce, &mut buffer);
    zeroize_bytes(&mut enc_key);
    zeroize_bytes(&mut mac_key);
    Ok(buffer)
}

/// 单个 KEK 封装槽（将 32 字节 DEK 用派生 KEK 认证加密保存）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WrappedKeySlot {
    pub slot_kind: KeySlotKind,
    pub salt_b64: String,
    pub kdf_rounds: u32,
    pub wrapped_dek: EncryptedEnvelope,
}

fn slot_aad(vault_id: &str, kind: KeySlotKind) -> String {
    let label = match kind {
        KeySlotKind::OsCredential => "os_credential",
        KeySlotKind::RecoveryKey => "recovery_key",
    };
    format!("fwvault:v1:{vault_id}:{label}")
}

fn wrap_dek_slot(
    vault_id: &str,
    slot_kind: KeySlotKind,
    secret_material: &[u8],
    dek: &SecretKey,
    kdf_rounds: u32,
) -> Result<WrappedKeySlot, CryptoError> {
    if secret_material.is_empty() || kdf_rounds == 0 {
        return Err(CryptoError::InvalidInput);
    }
    let salt = random_bytes_16(b"folderweave-kdf-salt-v1");
    let kek = derive_key_32(secret_material, &salt, kdf_rounds)?;
    let aad = slot_aad(vault_id, slot_kind);
    let wrapped_dek = encrypt_with_key(&kek, dek.as_bytes(), Some(&aad))?;
    Ok(WrappedKeySlot {
        slot_kind,
        salt_b64: BASE64_STANDARD.encode(salt),
        kdf_rounds,
        wrapped_dek,
    })
}

fn unwrap_dek_slot(
    vault_id: &str,
    expected_kind: KeySlotKind,
    slot: &WrappedKeySlot,
    secret_material: &[u8],
) -> Result<SecretKey, CryptoError> {
    if slot.slot_kind != expected_kind || slot.kdf_rounds == 0 {
        return Err(CryptoError::CorruptedEnvelope);
    }
    if secret_material.is_empty() {
        return Err(CryptoError::InvalidKey);
    }
    let salt = BASE64_STANDARD
        .decode(&slot.salt_b64)
        .map_err(|_| CryptoError::CorruptedEnvelope)?;
    if salt.len() != SALT_LEN {
        return Err(CryptoError::CorruptedEnvelope);
    }
    let kek = derive_key_32(secret_material, &salt, slot.kdf_rounds)?;
    let aad = slot_aad(vault_id, expected_kind);
    let mut raw_dek = decrypt_with_key(&kek, &slot.wrapped_dek, Some(&aad))?;
    if raw_dek.len() != KEY_LEN {
        zeroize_bytes(&mut raw_dek);
        return Err(CryptoError::CorruptedEnvelope);
    }
    let mut arr = [0u8; KEY_LEN];
    arr.copy_from_slice(&raw_dek);
    zeroize_bytes(&mut raw_dek);
    Ok(SecretKey::from_bytes(arr))
}

/// 保险库头：以双密钥槽分别保护同一 32 字节 DEK，无在线找回路径，绝不修改用户原件。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VaultHeader {
    pub version: u32,
    pub vault_id: String,
    pub scope: ProtectionScope,
    pub online_recovery_supported: bool,
    pub modifies_originals: bool,
    pub os_credential_slot: WrappedKeySlot,
    pub recovery_key_slot: WrappedKeySlot,
    pub dek_fingerprint_b64: String,
}

fn dek_fingerprint(dek: &SecretKey) -> String {
    let mac = hmac_sha256(dek.as_bytes(), DEK_ID_LABEL);
    BASE64_STANDARD.encode(mac)
}

/// 已解锁的保险库上下文：仅在内存中短暂持有 DEK，随锁定或析构立即零化。
#[derive(Debug)]
pub struct VaultContext {
    vault_id: String,
    dek: SecretKey,
}

impl VaultContext {
    pub fn vault_id(&self) -> &str {
        &self.vault_id
    }

    pub fn clone_context(&self) -> Self {
        Self {
            vault_id: self.vault_id.clone(),
            dek: self.dek.clone_key(),
        }
    }

    /// 加密任意织档内部管理数据或派生信封。
    pub fn encrypt_bytes(
        &self,
        plaintext: &[u8],
        aad: Option<&str>,
    ) -> Result<EncryptedEnvelope, CryptoError> {
        encrypt_with_key(&self.dek, plaintext, aad)
    }

    /// 解密并校验认证标签；失败时返回错误且不泄露明文。
    pub fn decrypt_bytes(
        &self,
        envelope: &EncryptedEnvelope,
        expected_aad: Option<&str>,
    ) -> Result<Vec<u8>, CryptoError> {
        decrypt_with_key(&self.dek, envelope, expected_aad)
    }

    /// 带目标类型守卫的加密入口：硬编码拒绝 `ProtectedTarget::UserOriginalFile`，保证用户原件永不被改写。
    pub fn encrypt_metadata_only(
        &self,
        target: ProtectedTarget,
        plaintext: &[u8],
        aad: Option<&str>,
    ) -> Result<EncryptedEnvelope, CryptoError> {
        if target == ProtectedTarget::UserOriginalFile {
            return Err(CryptoError::OriginalFileModificationForbidden);
        }
        self.encrypt_bytes(plaintext, aad)
    }
}

impl VaultHeader {
    /// 创建新保险库：生成随机 32 字节 DEK 与离线恢复密钥，并用系统凭据 KEK + 恢复密钥 KEK 双重封装。
    pub fn create(
        scope: ProtectionScope,
        os_credential: &str,
        kdf_rounds: u32,
    ) -> Result<(Self, String, VaultContext), CryptoError> {
        if os_credential.trim().is_empty() || kdf_rounds == 0 {
            return Err(CryptoError::InvalidInput);
        }
        let vault_id = Uuid::new_v4().to_string();
        let dek = SecretKey::generate();
        let recovery_key = generate_recovery_key();
        let normalized_recovery = normalize_recovery_key(&recovery_key)?;

        let os_credential_slot = wrap_dek_slot(
            &vault_id,
            KeySlotKind::OsCredential,
            os_credential.as_bytes(),
            &dek,
            kdf_rounds,
        )?;
        let recovery_key_slot = wrap_dek_slot(
            &vault_id,
            KeySlotKind::RecoveryKey,
            normalized_recovery.as_bytes(),
            &dek,
            kdf_rounds,
        )?;
        let header = Self {
            version: CRYPTO_FORMAT_VERSION,
            vault_id: vault_id.clone(),
            scope,
            online_recovery_supported: false,
            modifies_originals: false,
            os_credential_slot,
            recovery_key_slot,
            dek_fingerprint_b64: dek_fingerprint(&dek),
        };
        let ctx = VaultContext { vault_id, dek };
        Ok((header, recovery_key, ctx))
    }

    /// 使用默认强 KDF 轮数（`DEFAULT_KDF_ROUNDS`）创建新保险库。
    pub fn create_default(
        scope: ProtectionScope,
        os_credential: &str,
    ) -> Result<(Self, String, VaultContext), CryptoError> {
        Self::create(scope, os_credential, DEFAULT_KDF_ROUNDS)
    }

    pub fn validate(&self) -> Result<(), CryptoError> {
        if self.version > CRYPTO_FORMAT_VERSION {
            return Err(CryptoError::NewerFormat);
        }
        if self.version != CRYPTO_FORMAT_VERSION
            || self.online_recovery_supported
            || self.modifies_originals
        {
            return Err(CryptoError::PolicyViolation);
        }
        if Uuid::parse_str(&self.vault_id).is_err()
            || self.os_credential_slot.slot_kind != KeySlotKind::OsCredential
            || self.recovery_key_slot.slot_kind != KeySlotKind::RecoveryKey
        {
            return Err(CryptoError::CorruptedEnvelope);
        }
        Ok(())
    }

    pub fn to_json(&self) -> Result<String, CryptoError> {
        self.validate()?;
        serde_json::to_string(self).map_err(|_| CryptoError::CorruptedEnvelope)
    }

    pub fn from_json(raw: &str) -> Result<Self, CryptoError> {
        let header: VersionHeader =
            serde_json::from_str(raw).map_err(|_| CryptoError::CorruptedEnvelope)?;
        if header.version > CRYPTO_FORMAT_VERSION {
            return Err(CryptoError::NewerFormat);
        }
        let vault: Self = serde_json::from_str(raw).map_err(|_| CryptoError::CorruptedEnvelope)?;
        vault.validate()?;
        Ok(vault)
    }

    /// 使用绑定系统的凭据解锁保险库。凭据错误或槽位被篡改时拒绝且零明文泄露。
    pub fn unlock_with_os_credential(
        &self,
        os_credential: &str,
    ) -> Result<VaultContext, CryptoError> {
        self.validate()?;
        if os_credential.trim().is_empty() {
            return Err(CryptoError::InvalidKey);
        }
        let dek = unwrap_dek_slot(
            &self.vault_id,
            KeySlotKind::OsCredential,
            &self.os_credential_slot,
            os_credential.as_bytes(),
        )?;
        let fp = dek_fingerprint(&dek);
        if !constant_time_eq(fp.as_bytes(), self.dek_fingerprint_b64.as_bytes()) {
            return Err(CryptoError::AuthenticationFailed);
        }
        Ok(VaultContext {
            vault_id: self.vault_id.clone(),
            dek,
        })
    }

    /// 使用离线恢复密钥解锁保险库。
    pub fn unlock_with_recovery_key(
        &self,
        recovery_key: &str,
    ) -> Result<VaultContext, CryptoError> {
        self.validate()?;
        let normalized = normalize_recovery_key(recovery_key)?;
        let dek = unwrap_dek_slot(
            &self.vault_id,
            KeySlotKind::RecoveryKey,
            &self.recovery_key_slot,
            normalized.as_bytes(),
        )?;
        let fp = dek_fingerprint(&dek);
        if !constant_time_eq(fp.as_bytes(), self.dek_fingerprint_b64.as_bytes()) {
            return Err(CryptoError::AuthenticationFailed);
        }
        Ok(VaultContext {
            vault_id: self.vault_id.clone(),
            dek,
        })
    }

    /// 在持有有效已解锁上下文的前提下轮换系统凭据槽，不重加密已落盘密文也不修改原件。
    pub fn rotate_os_credential(
        &mut self,
        context: &VaultContext,
        new_os_credential: &str,
        kdf_rounds: u32,
    ) -> Result<(), CryptoError> {
        self.validate()?;
        if context.vault_id != self.vault_id {
            return Err(CryptoError::InvalidKey);
        }
        let fp = dek_fingerprint(&context.dek);
        if !constant_time_eq(fp.as_bytes(), self.dek_fingerprint_b64.as_bytes()) {
            return Err(CryptoError::AuthenticationFailed);
        }
        if new_os_credential.trim().is_empty() || kdf_rounds == 0 {
            return Err(CryptoError::InvalidInput);
        }
        self.os_credential_slot = wrap_dek_slot(
            &self.vault_id,
            KeySlotKind::OsCredential,
            new_os_credential.as_bytes(),
            &context.dek,
            kdf_rounds,
        )?;
        Ok(())
    }

    /// 在线恢复入口：按 Q123 冻结红线，系统凭据与离线恢复密钥均遗失时绝不提供任何云找回或绕过途径。
    pub fn attempt_online_recovery(&self) -> Result<(), CryptoError> {
        Err(CryptoError::OnlineRecoveryUnsupported)
    }
}

/// 派生访问令牌：绑定派发时的 `session_epoch` 与具体派生面，用于拦截旧窗口与迟到异步响应。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccessToken {
    pub session_epoch: u64,
    pub surface: DerivedSurface,
}

/// 锁定执行后的审计结果，用于验证内存零化、任务撤销与临时文件清零状态。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LockAuditReport {
    pub trigger: AutoLockTrigger,
    pub new_epoch: u64,
    pub dek_dropped: bool,
    pub purged_cache_entries: usize,
    pub revoked_task_handles: usize,
    pub purged_temp_files: usize,
    pub remaining_temp_files: Vec<PathBuf>,
}

/// 锁定守卫当前只读状态快照。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LockStatus {
    pub locked: bool,
    pub session_epoch: u64,
    pub last_trigger: Option<AutoLockTrigger>,
    pub reauth_required: bool,
    pub wrong_key_attempts: u32,
    pub covered_surfaces: Vec<DerivedSurface>,
    pub active_task_handles: usize,
    pub cached_plaintext_entries: usize,
    pub registered_temp_files: usize,
}

/// H03 派生内容锁定守卫（`LockSession` / `DerivedLockGuard`）：
/// - 维护单调递增 `session_epoch` 与 `locked` 状态；
/// - 覆盖全部 6 类派生面：`Attachments`, `Snapshots`, `FulltextIndex`, `PreviewCache`, `TempOutputs`, `TaskHandles`；
/// - 锁定时零化并丢弃内存 DEK、清除派生明文缓存、撤销活跃任务句柄、覆写删除临时输出文件；
/// - 拦截锁定期间与解锁后一切携带旧纪元的迟到响应或窗口访问；
/// - 解锁须显式重新授权并校验锁定期间无明文临时文件残留。
pub struct LockSession {
    vault_header: VaultHeader,
    active_vault: Option<VaultContext>,
    config: EncryptionConfig,
    session_epoch: u64,
    locked: bool,
    reauth_required: bool,
    last_trigger: Option<AutoLockTrigger>,
    wrong_key_attempts: u32,
    surface_caches: BTreeMap<DerivedSurface, BTreeMap<String, Vec<u8>>>,
    active_task_handles: BTreeSet<String>,
    temp_output_files: BTreeSet<PathBuf>,
    leaked_temp_paths: Vec<PathBuf>,
}

pub type DerivedLockGuard = LockSession;

fn scrub_and_remove_temp_file(path: &Path) -> io::Result<()> {
    let meta = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(err),
    };
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "refuse to scrub non-regular or symlink temp file",
        ));
    }
    let len = meta.len();
    if len > 0 {
        if let Ok(mut file) = fs::OpenOptions::new().write(true).open(path) {
            let zeros = [0u8; 4096];
            let mut remaining = len;
            let _ = file.seek(SeekFrom::Start(0));
            while remaining > 0 {
                let chunk = (remaining as usize).min(zeros.len());
                if file.write_all(&zeros[..chunk]).is_err() {
                    break;
                }
                remaining -= chunk as u64;
            }
            let _ = file.sync_all();
        }
    }
    fs::remove_file(path)
}

impl LockSession {
    /// 以已解锁状态创建会话（初始 `session_epoch = 1`）。
    pub fn new_unlocked(
        vault_header: VaultHeader,
        context: VaultContext,
        config: EncryptionConfig,
    ) -> Result<Self, CryptoError> {
        vault_header.validate()?;
        config.validate()?;
        if context.vault_id != vault_header.vault_id {
            return Err(CryptoError::InvalidKey);
        }
        Ok(Self {
            vault_header,
            active_vault: Some(context),
            config,
            session_epoch: 1,
            locked: false,
            reauth_required: false,
            last_trigger: None,
            wrong_key_attempts: 0,
            surface_caches: BTreeMap::new(),
            active_task_handles: BTreeSet::new(),
            temp_output_files: BTreeSet::new(),
            leaked_temp_paths: Vec::new(),
        })
    }

    /// 以锁定状态创建会话（初始 `session_epoch = 1`，需显式重新授权解锁）。
    pub fn new_locked(
        vault_header: VaultHeader,
        config: EncryptionConfig,
    ) -> Result<Self, CryptoError> {
        vault_header.validate()?;
        config.validate()?;
        Ok(Self {
            vault_header,
            active_vault: None,
            config,
            session_epoch: 1,
            locked: true,
            reauth_required: true,
            last_trigger: Some(AutoLockTrigger::Manual),
            wrong_key_attempts: 0,
            surface_caches: BTreeMap::new(),
            active_task_handles: BTreeSet::new(),
            temp_output_files: BTreeSet::new(),
            leaked_temp_paths: Vec::new(),
        })
    }

    pub fn session_epoch(&self) -> u64 {
        self.session_epoch
    }

    pub fn is_locked(&self) -> bool {
        self.locked
    }

    pub fn config(&self) -> &EncryptionConfig {
        &self.config
    }

    pub fn vault_header(&self) -> &VaultHeader {
        &self.vault_header
    }

    pub fn status(&self) -> LockStatus {
        let cached_plaintext_entries = self.surface_caches.values().map(BTreeMap::len).sum();
        LockStatus {
            locked: self.locked,
            session_epoch: self.session_epoch,
            last_trigger: self.last_trigger,
            reauth_required: self.reauth_required,
            wrong_key_attempts: self.wrong_key_attempts,
            covered_surfaces: self.config.derived_surfaces_covered.clone(),
            active_task_handles: self.active_task_handles.len(),
            cached_plaintext_entries,
            registered_temp_files: self.temp_output_files.len(),
        }
    }

    /// 签发绑定当前纪元的派生面访问令牌。锁定中或待重授权时拒绝。
    pub fn issue_access_token(&self, surface: DerivedSurface) -> Result<AccessToken, LockError> {
        if self.locked || self.active_vault.is_none() {
            return Err(LockError::Locked);
        }
        if self.reauth_required {
            return Err(LockError::ReauthRequired);
        }
        if !self.config.derived_surfaces_covered.contains(&surface) {
            return Err(LockError::InvalidState);
        }
        Ok(AccessToken {
            session_epoch: self.session_epoch,
            surface,
        })
    }

    /// 校验对任意派生面的访问请求：锁定中返回 `Locked`，携带旧纪元返回 `StaleEpoch`。
    pub fn authorize_access(
        &self,
        surface: DerivedSurface,
        presented_epoch: u64,
    ) -> Result<(), LockError> {
        if self.locked || self.active_vault.is_none() {
            return Err(LockError::Locked);
        }
        if self.reauth_required {
            return Err(LockError::ReauthRequired);
        }
        if presented_epoch != self.session_epoch {
            return Err(LockError::StaleEpoch);
        }
        if !self.config.derived_surfaces_covered.contains(&surface) {
            return Err(LockError::InvalidState);
        }
        Ok(())
    }

    /// 校验携带令牌的异步响应或旧窗口回调是否仍被允许落地。
    pub fn verify_response(&self, token: AccessToken) -> Result<(), LockError> {
        self.authorize_access(token.surface, token.session_epoch)
    }

    /// 获取当前已解锁的保险库上下文（严格检查锁定状态与纪元）。
    pub fn vault(&self, presented_epoch: u64) -> Result<&VaultContext, LockError> {
        if self.locked {
            return Err(LockError::Locked);
        }
        if self.reauth_required {
            return Err(LockError::ReauthRequired);
        }
        if presented_epoch != self.session_epoch {
            return Err(LockError::StaleEpoch);
        }
        self.active_vault.as_ref().ok_or(LockError::Locked)
    }

    /// 写入派生面内存明文缓存（锁定时将全部零化销毁）。若当前被拒则立刻零化丢弃输入数据。
    pub fn put_derived_cache(
        &mut self,
        surface: DerivedSurface,
        key: String,
        mut plaintext: Vec<u8>,
        presented_epoch: u64,
    ) -> Result<(), LockError> {
        if let Err(err) = self.authorize_access(surface, presented_epoch) {
            zeroize_bytes(&mut plaintext);
            return Err(err);
        }
        if let Some(mut old) = self
            .surface_caches
            .entry(surface)
            .or_default()
            .insert(key, plaintext)
        {
            zeroize_bytes(&mut old);
        }
        Ok(())
    }

    /// 读取派生面内存明文缓存。
    pub fn get_derived_cache(
        &self,
        surface: DerivedSurface,
        key: &str,
        presented_epoch: u64,
    ) -> Result<Option<&[u8]>, LockError> {
        self.authorize_access(surface, presented_epoch)?;
        Ok(self
            .surface_caches
            .get(&surface)
            .and_then(|bucket| bucket.get(key))
            .map(Vec::as_slice))
    }

    /// 注册活跃异步任务句柄，返回绑定当前纪元的令牌；锁定将立即撤销全部句柄。
    pub fn register_task_handle(
        &mut self,
        task_id: String,
        presented_epoch: u64,
    ) -> Result<AccessToken, LockError> {
        self.authorize_access(DerivedSurface::TaskHandles, presented_epoch)?;
        if task_id.trim().is_empty() {
            return Err(LockError::InvalidState);
        }
        self.active_task_handles.insert(task_id);
        Ok(AccessToken {
            session_epoch: self.session_epoch,
            surface: DerivedSurface::TaskHandles,
        })
    }

    /// 校验迟到的异步任务结果：锁定中返回 `Locked`，纪元过期或句柄已被撤销返回 `StaleEpoch`。
    pub fn accept_task_result<T>(
        &self,
        task_id: &str,
        token: AccessToken,
        payload: T,
    ) -> Result<T, LockError> {
        if token.surface != DerivedSurface::TaskHandles {
            return Err(LockError::InvalidState);
        }
        self.authorize_access(DerivedSurface::TaskHandles, token.session_epoch)?;
        if !self.active_task_handles.contains(task_id) {
            return Err(LockError::StaleEpoch);
        }
        Ok(payload)
    }

    /// 登记磁盘明文临时输出文件，供锁定时覆写清零并删除。
    pub fn register_temp_output(
        &mut self,
        path: PathBuf,
        presented_epoch: u64,
    ) -> Result<(), LockError> {
        self.authorize_access(DerivedSurface::TempOutputs, presented_epoch)?;
        self.temp_output_files.insert(path);
        Ok(())
    }

    /// 触发锁定（手动 / 空闲 / 锁屏）：
    /// 1. 单调递增 `session_epoch`，标记 `locked = true` 与 `reauth_required = true`；
    /// 2. 丢弃并零化内存中的 DEK；
    /// 3. 零化并清空所有六大派生面的内存明文缓存；
    /// 4. 撤销全部在途任务句柄；
    /// 5. 覆写并删除已登记的明文临时输出文件，记录任何未能清理的路径供解锁审计。
    pub fn lock(&mut self, trigger: AutoLockTrigger) -> LockAuditReport {
        self.session_epoch = self.session_epoch.saturating_add(1);
        self.locked = true;
        self.reauth_required = true;
        self.last_trigger = Some(trigger);

        let dek_dropped = self.active_vault.take().is_some();

        let mut purged_cache_entries = 0usize;
        for bucket in self.surface_caches.values_mut() {
            for value in bucket.values_mut() {
                zeroize_bytes(value);
                purged_cache_entries += 1;
            }
            bucket.clear();
        }
        self.surface_caches.clear();

        let revoked_task_handles = self.active_task_handles.len();
        self.active_task_handles.clear();

        let mut purged_temp_files = 0usize;
        let mut remaining_temp_files = Vec::new();
        let tracked: Vec<PathBuf> = self.temp_output_files.iter().cloned().collect();
        self.temp_output_files.clear();
        for path in tracked {
            match scrub_and_remove_temp_file(&path) {
                Ok(()) => {
                    if path.exists() {
                        remaining_temp_files.push(path);
                    } else {
                        purged_temp_files += 1;
                    }
                }
                Err(_) => {
                    if path.exists() {
                        remaining_temp_files.push(path);
                    }
                }
            }
        }
        self.leaked_temp_paths = remaining_temp_files.clone();

        LockAuditReport {
            trigger,
            new_epoch: self.session_epoch,
            dek_dropped,
            purged_cache_entries,
            revoked_task_handles,
            purged_temp_files,
            remaining_temp_files,
        }
    }

    /// 审计锁定期间是否遗留了任何未清除的明文临时文件。
    pub fn verify_no_plaintext_temp_leaks(&self) -> Result<(), LockError> {
        let mut still_present = false;
        for path in &self.leaked_temp_paths {
            if fs::symlink_metadata(path).is_ok() {
                still_present = true;
                break;
            }
        }
        if still_present {
            return Err(LockError::TempLeakDetected);
        }
        Ok(())
    }

    /// 若有外部目录需要一同审计无明文临时文件泄漏，可在解锁前额外校验。
    pub fn verify_temp_dir_clean(&self, temp_dir: &Path) -> Result<(), LockError> {
        self.verify_no_plaintext_temp_leaks()?;
        match fs::read_dir(temp_dir) {
            Ok(mut entries) => {
                if entries.next().is_some() {
                    return Err(LockError::TempLeakDetected);
                }
                Ok(())
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(_) => Err(LockError::TempLeakDetected),
        }
    }

    fn finish_unlock(&mut self, context: VaultContext) -> Result<u64, LockError> {
        self.verify_no_plaintext_temp_leaks()?;
        self.leaked_temp_paths.clear();
        self.session_epoch = self.session_epoch.saturating_add(1);
        self.active_vault = Some(context);
        self.locked = false;
        self.reauth_required = false;
        self.wrong_key_attempts = 0;
        Ok(self.session_epoch)
    }

    /// 使用系统凭据解锁：必须显式确认重新授权（`explicit_reauth == true`），校验无临时明文泄漏并递增纪元。
    pub fn unlock_with_os_credential(
        &mut self,
        os_credential: &str,
        explicit_reauth: bool,
    ) -> Result<u64, LockError> {
        if self.reauth_required && !explicit_reauth {
            return Err(LockError::ReauthRequired);
        }
        match self.vault_header.unlock_with_os_credential(os_credential) {
            Ok(ctx) => self.finish_unlock(ctx),
            Err(_) => {
                self.wrong_key_attempts = self.wrong_key_attempts.saturating_add(1);
                self.locked = true;
                self.active_vault = None;
                Err(LockError::InvalidCredential)
            }
        }
    }

    /// 使用离线恢复密钥解锁：同样要求显式重新授权、零化验证与新会话纪元。
    pub fn unlock_with_recovery_key(
        &mut self,
        recovery_key: &str,
        explicit_reauth: bool,
    ) -> Result<u64, LockError> {
        if self.reauth_required && !explicit_reauth {
            return Err(LockError::ReauthRequired);
        }
        match self.vault_header.unlock_with_recovery_key(recovery_key) {
            Ok(ctx) => self.finish_unlock(ctx),
            Err(_) => {
                self.wrong_key_attempts = self.wrong_key_attempts.saturating_add(1);
                self.locked = true;
                self.active_vault = None;
                Err(LockError::InvalidCredential)
            }
        }
    }

    /// 严禁在线找回入口。
    pub fn attempt_online_recovery(&self) -> Result<(), LockError> {
        Err(LockError::OnlineRecoveryUnsupported)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use tempfile::TempDir;

    fn hex_lower(bytes: &[u8]) -> String {
        use std::fmt::Write as _;
        bytes
            .iter()
            .fold(String::with_capacity(bytes.len() * 2), |mut out, b| {
                let _ = write!(out, "{b:02x}");
                out
            })
    }

    #[test]
    fn default_config_matches_delivery_crypto_v1_contract() {
        let fixture: Value =
            serde_json::from_str(include_str!("../../../tests/delivery-crypto-v1.json")).unwrap();
        let section = &fixture["encryptionAndLock"];
        let cfg = EncryptionConfig::default();
        assert!(cfg.validate().is_ok());

        assert_eq!(cfg.encryption_enabled, section["defaultEncryptionEnabled"]);
        assert_eq!(cfg.app_lock_enabled, section["defaultAppLockEnabled"]);
        assert_eq!(
            serde_json::to_value(&cfg.triggers).unwrap(),
            section["autoLockTriggers"]
        );
        assert_eq!(
            cfg.online_recovery_supported,
            section["onlineRecoverySupported"]
        );
        assert_eq!(cfg.modifies_originals, section["modifiesOriginals"]);
        assert_eq!(cfg.wrong_key_action, section["wrongKeyAction"]);
        assert_eq!(
            serde_json::to_value(&cfg.derived_surfaces_covered).unwrap(),
            section["derivedSurfacesCovered"]
        );
        assert_eq!(
            cfg.stale_response_blocked_when_locked,
            section["staleResponseBlockedWhenLocked"]
        );
        assert_eq!(
            cfg.reauth_required_on_unlock,
            section["reauthRequiredOnUnlock"]
        );
    }

    #[test]
    fn config_validation_rejects_policy_red_line_violations_and_newer_version() {
        let online = EncryptionConfig {
            online_recovery_supported: true,
            ..Default::default()
        };
        assert_eq!(online.validate(), Err(CryptoError::PolicyViolation));

        let originals = EncryptionConfig {
            modifies_originals: true,
            ..Default::default()
        };
        assert_eq!(originals.validate(), Err(CryptoError::PolicyViolation));

        let mut missing_surface = EncryptionConfig::default();
        missing_surface
            .derived_surfaces_covered
            .retain(|s| *s != DerivedSurface::TaskHandles);
        assert_eq!(
            missing_surface.validate(),
            Err(CryptoError::PolicyViolation)
        );

        let newer_json = r#"{"version":99}"#;
        assert_eq!(
            EncryptionConfig::parse_json(newer_json),
            Err(CryptoError::NewerFormat)
        );
    }

    #[test]
    fn hmac_sha256_matches_rfc4231_test_vectors() {
        // RFC 4231 Test Case 1
        let key1 = [0x0bu8; 20];
        let mac1 = hmac_sha256(&key1, b"Hi There");
        assert_eq!(
            hex_lower(&mac1),
            "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
        );

        // RFC 4231 Test Case 2
        let mac2 = hmac_sha256(b"Jefe", b"what do ya want for nothing?");
        assert_eq!(
            hex_lower(&mac2),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );

        // RFC 4231 Test Case 6 (key > 64 bytes)
        let key6 = [0xaau8; 131];
        let mac6 = hmac_sha256(
            &key6,
            b"Test Using Larger Than Block-Size Key - Hash Key First",
        );
        assert_eq!(
            hex_lower(&mac6),
            "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54"
        );
    }

    #[test]
    fn pbkdf2_hmac_sha256_matches_standard_vectors() {
        // RFC 6070 / PBKDF2-HMAC-SHA256 known vectors
        let dk1 = pbkdf2_hmac_sha256(b"password", b"salt", 1, 32).unwrap();
        assert_eq!(
            hex_lower(&dk1),
            "120fb6cffcf8b32c43e7225256c4f837a86548c92ccc35480805987cb70be17b"
        );

        let dk2 = pbkdf2_hmac_sha256(b"password", b"salt", 2, 32).unwrap();
        assert_eq!(
            hex_lower(&dk2),
            "ae4d0c95af6b46d32d0adff928f06dd02a303f8ef3c251dfd6e2d85a95474c43"
        );

        assert_eq!(
            pbkdf2_hmac_sha256(b"pw", b"salt", 0, 32),
            Err(CryptoError::InvalidInput)
        );
    }

    #[test]
    fn encrypt_then_mac_rejects_wrong_key_and_any_tampering_without_leak() {
        let key = SecretKey::generate();
        let wrong_key = SecretKey::generate();
        let secret_msg = b"TOP-SECRET-PROJECT-ANNOTATION-2026";
        let aad = Some("project:alpha:metadata");

        let env = encrypt_with_key(&key, secret_msg, aad).unwrap();
        // Ciphertext must not contain plaintext
        let ct_bytes = BASE64_STANDARD.decode(&env.ciphertext_b64).unwrap();
        assert_ne!(ct_bytes.as_slice(), secret_msg);

        // Correct decrypt succeeds
        let recovered = decrypt_with_key(&key, &env, aad).unwrap();
        assert_eq!(recovered, secret_msg);

        // Wrong key rejected
        assert_eq!(
            decrypt_with_key(&wrong_key, &env, aad),
            Err(CryptoError::AuthenticationFailed)
        );

        // Wrong AAD rejected
        assert_eq!(
            decrypt_with_key(&key, &env, Some("project:beta:metadata")),
            Err(CryptoError::AuthenticationFailed)
        );

        // Tampered ciphertext byte rejected
        let mut tampered_ct = env.clone();
        let mut raw_ct = BASE64_STANDARD.decode(&tampered_ct.ciphertext_b64).unwrap();
        raw_ct[0] ^= 0x01;
        tampered_ct.ciphertext_b64 = BASE64_STANDARD.encode(&raw_ct);
        assert_eq!(
            decrypt_with_key(&key, &tampered_ct, aad),
            Err(CryptoError::AuthenticationFailed)
        );

        // Tampered tag rejected
        let mut tampered_tag = env.clone();
        let mut raw_tag = BASE64_STANDARD.decode(&tampered_tag.tag_b64).unwrap();
        raw_tag[31] ^= 0x80;
        tampered_tag.tag_b64 = BASE64_STANDARD.encode(&raw_tag);
        assert_eq!(
            decrypt_with_key(&key, &tampered_tag, aad),
            Err(CryptoError::AuthenticationFailed)
        );

        // Tampered nonce rejected
        let mut tampered_nonce = env.clone();
        let mut raw_nonce = BASE64_STANDARD.decode(&tampered_nonce.nonce_b64).unwrap();
        raw_nonce[0] ^= 0x40;
        tampered_nonce.nonce_b64 = BASE64_STANDARD.encode(&raw_nonce);
        assert_eq!(
            decrypt_with_key(&key, &tampered_nonce, aad),
            Err(CryptoError::AuthenticationFailed)
        );

        // Newer format version rejected
        let mut future_env = env;
        future_env.version = CRYPTO_FORMAT_VERSION + 1;
        assert_eq!(
            decrypt_with_key(&key, &future_env, aad),
            Err(CryptoError::NewerFormat)
        );
    }

    #[test]
    fn double_key_vault_protects_dek_rejects_wrong_credentials_and_blocks_originals() {
        let (mut header, recovery_key, ctx) =
            VaultHeader::create(ProtectionScope::Project, "os-cred-secret-1", 1_000).unwrap();
        assert!(!header.online_recovery_supported);
        assert!(!header.modifies_originals);
        assert_eq!(
            header.attempt_online_recovery(),
            Err(CryptoError::OnlineRecoveryUnsupported)
        );

        // Encrypting user original files is hard-blocked
        assert_eq!(
            ctx.encrypt_metadata_only(ProtectedTarget::UserOriginalFile, b"user-drawing.dwg", None),
            Err(CryptoError::OriginalFileModificationForbidden)
        );

        // Encrypting management metadata succeeds
        let meta_env = ctx
            .encrypt_metadata_only(
                ProtectedTarget::ProjectDatabase,
                b"sqlite-management-payload",
                Some("db:v1"),
            )
            .unwrap();

        // Wrong OS credential rejected
        assert_eq!(
            header
                .unlock_with_os_credential("wrong-os-cred")
                .unwrap_err(),
            CryptoError::AuthenticationFailed
        );

        // Wrong recovery key rejected
        let other_recovery = generate_recovery_key();
        assert_eq!(
            header
                .unlock_with_recovery_key(&other_recovery)
                .unwrap_err(),
            CryptoError::AuthenticationFailed
        );

        // Unlock with OS credential recovers identical DEK and decrypts metadata
        let ctx_os = header
            .unlock_with_os_credential("os-cred-secret-1")
            .unwrap();
        assert_eq!(
            ctx_os.decrypt_bytes(&meta_env, Some("db:v1")).unwrap(),
            b"sqlite-management-payload"
        );

        // Unlock with offline recovery key (even lowercase / without hyphens) recovers identical DEK
        let messy_recovery = recovery_key.to_lowercase().replace('-', " ");
        let ctx_rec = header.unlock_with_recovery_key(&messy_recovery).unwrap();
        assert_eq!(
            ctx_rec.decrypt_bytes(&meta_env, Some("db:v1")).unwrap(),
            b"sqlite-management-payload"
        );

        // Rotate OS credential while keeping recovery key & existing encrypted payloads valid
        header
            .rotate_os_credential(&ctx_rec, "os-cred-rotated-2", 1_000)
            .unwrap();
        assert_eq!(
            header
                .unlock_with_os_credential("os-cred-secret-1")
                .unwrap_err(),
            CryptoError::AuthenticationFailed
        );
        let ctx_rotated = header
            .unlock_with_os_credential("os-cred-rotated-2")
            .unwrap();
        assert_eq!(
            ctx_rotated.decrypt_bytes(&meta_env, Some("db:v1")).unwrap(),
            b"sqlite-management-payload"
        );

        // Cross-vault slot replay must fail AAD / fingerprint verification
        let (other_header, _, _) =
            VaultHeader::create_default(ProtectionScope::Project, "other-cred").unwrap();
        let mut spliced = header.clone();
        spliced.os_credential_slot = other_header.os_credential_slot.clone();
        assert_eq!(
            spliced.unlock_with_os_credential("other-cred").unwrap_err(),
            CryptoError::AuthenticationFailed
        );

        // JSON serialization roundtrip + future format version rejection
        let serialized = header.to_json().unwrap();
        let parsed = VaultHeader::from_json(&serialized).unwrap();
        assert_eq!(parsed, header);
        assert_eq!(
            VaultHeader::from_json(r#"{"version":99}"#),
            Err(CryptoError::NewerFormat)
        );
    }

    #[test]
    fn derived_lock_guard_blocks_all_six_surfaces_and_stale_responses_and_purges_temp() {
        let tmp = TempDir::new().unwrap();
        let temp_out = tmp.path().join("preview-render.tmp");
        fs::write(&temp_out, b"SENSITIVE-PLAINTEXT-TEMP-DATA").unwrap();

        let (header, recovery_key, ctx) =
            VaultHeader::create(ProtectionScope::Workspace, "os-pass-99", 1_000).unwrap();
        let mut guard =
            DerivedLockGuard::new_unlocked(header, ctx, EncryptionConfig::default()).unwrap();

        let epoch1 = guard.session_epoch();
        assert_eq!(epoch1, 1);
        assert!(!guard.is_locked());

        // Populate caches across derived surfaces, register task handle and temp file
        for surface in DerivedSurface::ALL {
            guard
                .put_derived_cache(surface, "k1".into(), b"plaintext-derived".to_vec(), epoch1)
                .unwrap();
        }
        let task_token = guard
            .register_task_handle("ocr-job-42".into(), epoch1)
            .unwrap();
        let index_token = guard
            .issue_access_token(DerivedSurface::FulltextIndex)
            .unwrap();
        guard
            .register_temp_output(temp_out.clone(), epoch1)
            .unwrap();

        // Trigger lock via ScreenLock
        let report = guard.lock(AutoLockTrigger::ScreenLock);
        assert!(guard.is_locked());
        assert_eq!(report.trigger, AutoLockTrigger::ScreenLock);
        assert_eq!(report.new_epoch, epoch1 + 1);
        assert!(report.dek_dropped);
        assert_eq!(report.purged_cache_entries, 6);
        assert_eq!(report.revoked_task_handles, 1);
        assert_eq!(report.purged_temp_files, 1);
        assert!(report.remaining_temp_files.is_empty());
        assert!(
            !temp_out.exists(),
            "temp plaintext output must be scrubbed and removed on lock"
        );

        // All 6 derived surfaces MUST be blocked while locked (both old epoch and current epoch)
        for surface in DerivedSurface::ALL {
            assert_eq!(
                guard.authorize_access(surface, epoch1),
                Err(LockError::Locked)
            );
            assert_eq!(
                guard.authorize_access(surface, report.new_epoch),
                Err(LockError::Locked)
            );
            assert_eq!(
                guard.get_derived_cache(surface, "k1", epoch1),
                Err(LockError::Locked)
            );
        }

        // Late async task response & stale index response rejected while locked
        assert_eq!(
            guard.accept_task_result("ocr-job-42", task_token, "late-ocr-text"),
            Err(LockError::Locked)
        );
        assert_eq!(guard.verify_response(index_token), Err(LockError::Locked));
        assert_eq!(guard.vault(epoch1).unwrap_err(), LockError::Locked);

        // Unlock without explicit reauth rejected
        assert_eq!(
            guard.unlock_with_os_credential("os-pass-99", false),
            Err(LockError::ReauthRequired)
        );
        assert!(guard.is_locked());

        // Unlock with wrong key rejected, remains locked, increments counter
        assert_eq!(
            guard.unlock_with_os_credential("wrong-pass", true),
            Err(LockError::InvalidCredential)
        );
        assert!(guard.is_locked());
        assert_eq!(guard.status().wrong_key_attempts, 1);

        // Unlock with recovery key + explicit reauth succeeds and advances epoch again
        let epoch3 = guard.unlock_with_recovery_key(&recovery_key, true).unwrap();
        assert_eq!(epoch3, report.new_epoch + 1);
        assert!(!guard.is_locked());

        // Pre-lock stale tokens & late responses MUST STILL be rejected after unlock!
        assert_eq!(
            guard.verify_response(index_token),
            Err(LockError::StaleEpoch)
        );
        assert_eq!(
            guard.accept_task_result("ocr-job-42", task_token, "late-ocr-text"),
            Err(LockError::StaleEpoch)
        );
        for surface in DerivedSurface::ALL {
            // Caches were purged on lock so new epoch sees empty cache
            assert_eq!(guard.get_derived_cache(surface, "k1", epoch3), Ok(None));
        }
    }

    #[test]
    fn unlock_rejects_if_plaintext_temp_file_leaked_during_lock() {
        let tmp = TempDir::new().unwrap();
        let leaked_dir_path = tmp.path().join("cannot-unlink-dir");
        fs::create_dir(&leaked_dir_path).unwrap();

        let (header, _recovery_key, ctx) =
            VaultHeader::create(ProtectionScope::Project, "os-pass", 1_000).unwrap();
        let mut guard =
            DerivedLockGuard::new_unlocked(header, ctx, EncryptionConfig::default()).unwrap();
        let epoch1 = guard.session_epoch();

        // Register a non-regular path so scrub_and_remove_temp_file refuses to unlink it -> simulates leak
        guard
            .register_temp_output(leaked_dir_path.clone(), epoch1)
            .unwrap();
        let report = guard.lock(AutoLockTrigger::Idle);
        assert_eq!(report.remaining_temp_files, vec![leaked_dir_path.clone()]);

        // Unlock MUST fail with TempLeakDetected while leaked artifact remains
        assert_eq!(
            guard.unlock_with_os_credential("os-pass", true),
            Err(LockError::TempLeakDetected)
        );
        assert!(guard.is_locked());

        // Once leaked path is removed, unlock succeeds cleanly
        fs::remove_dir(&leaked_dir_path).unwrap();
        let epoch3 = guard.unlock_with_os_credential("os-pass", true).unwrap();
        assert_eq!(epoch3, 3);
        assert!(!guard.is_locked());
    }
}
