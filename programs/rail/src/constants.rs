use anchor_lang::prelude::*;

#[constant]
pub const CONFIG_SEED: &[u8] = b"config";
#[constant]
pub const SHARE_MINT_SEED: &[u8] = b"share-mint";
#[constant]
pub const USDC_VAULT_SEED: &[u8] = b"usdc-vault";
#[constant]
pub const DIST_VAULT_SEED: &[u8] = b"dist-vault";
#[constant]
pub const INVESTOR_SEED: &[u8] = b"investor";
#[constant]
pub const OFFERING_SEED: &[u8] = b"offering";
#[constant]
pub const SUBSCRIPTION_SEED: &[u8] = b"sub";
#[constant]
pub const ASSET_SEED: &[u8] = b"asset";
#[constant]
pub const REPORT_SEED: &[u8] = b"report";

#[constant]
pub const DISTRIBUTION_SEED: &[u8] = b"dist";

/// Longest an offering may stay open.
pub const MAX_OFFERING_SECS: i64 = 90 * 24 * 3600;
/// Wait before anyone may send a revoked subscriber's money home.
pub const REFUND_GRACE_SECS: i64 = 14 * 24 * 3600;

pub const ACC_SCALE: u128 = 1_000_000_000_000;

/// ISO 3166-1 numeric codes the rail refuses: the onshore market (KR) plus CN and US.
pub const BLOCKED_JURISDICTIONS: [u16; 3] = [410, 156, 840];
