use anchor_lang::prelude::*;

#[account]
#[derive(InitSpace)]
pub struct Config {
    pub issuer: Pubkey,
    pub verifier: Pubkey,
    pub custodian: Pubkey,
    pub reporter: Pubkey,
    pub usdc_mint: Pubkey,
    pub share_mint: Pubkey,
    pub unit_price: u64,
    pub cap_units: u64,
    pub issued_units: u64,
    pub max_holders: u32,
    pub max_units_per_holder: u64,
    pub holder_count: u32,
    pub acc_per_unit: u128,
    pub current_round: u32,
    pub round_open: bool,
    pub proceeds_available: u64,
    pub asset_count: u32,
    pub bump: u8,
    pub share_mint_bump: u8,
}

#[account]
#[derive(InitSpace)]
pub struct Investor {
    pub owner: Pubkey,
    pub jurisdiction: u16,
    pub eligible: bool,
    pub units: u64,
    pub last_acc: u128,
    pub pending: u64,
    pub claimed: u64,
    pub bump: u8,
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, PartialEq, Eq, InitSpace, Debug)]
pub enum OfferingStatus {
    Open,
    Succeeded,
    Failed,
}

#[account]
#[derive(InitSpace)]
pub struct Offering {
    pub round: u32,
    pub target: u64,
    pub deadline: i64,
    pub raised: u64,
    pub status: OfferingStatus,
    pub closed_at: i64,
    pub bump: u8,
}

#[account]
#[derive(InitSpace)]
pub struct Subscription {
    pub round: u32,
    pub owner: Pubkey,
    pub amount: u64,
    pub settled: bool,
    pub bump: u8,
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, PartialEq, Eq, InitSpace, Debug)]
pub enum AssetKind {
    FixedIncome,
    PerformanceLinked,
}

#[account]
#[derive(InitSpace)]
pub struct Asset {
    pub id: u32,
    #[max_len(32)]
    pub name: String,
    pub kind: AssetKind,
    pub added_at: i64,
    pub bump: u8,
}

#[account]
#[derive(InitSpace)]
pub struct Report {
    pub asset_id: u32,
    pub period: u32,
    pub hash: [u8; 32],
    pub submitted_at: i64,
    pub bump: u8,
}

#[account]
#[derive(InitSpace)]
pub struct Pledge {
    pub owner: Pubkey,
    pub lender: Pubkey,
    pub units: u64,
    pub due: i64,
    pub lent: u64,
    pub repay: u64,
    pub bump: u8,
}

/// Open pledges in which this wallet is the lender. While it is above zero the
/// wallet must keep one unit it can't move, so a foreclosure never needs a new
/// holder slot.
#[account]
#[derive(InitSpace)]
pub struct Lending {
    pub lender: Pubkey,
    pub open: u32,
    pub bump: u8,
}

#[account]
#[derive(InitSpace)]
pub struct DistributionRecord {
    pub asset_id: u32,
    pub period: u32,
    pub amount: u64,
    pub reported: bool,
    pub bump: u8,
}

#[event]
pub struct InvestorApproved {
    pub owner: Pubkey,
    pub jurisdiction: u16,
}

#[event]
pub struct Subscribed {
    pub round: u32,
    pub owner: Pubkey,
    pub amount_usdc: u64,
    pub raised_usdc: u64,
}

#[event]
pub struct OfferingClosed {
    pub round: u32,
    pub raised_usdc: u64,
    pub target_usdc: u64,
    pub succeeded: bool,
}

#[event]
pub struct Refunded {
    pub round: u32,
    pub owner: Pubkey,
    pub caller: Pubkey,
    pub amount_usdc: u64,
}

#[event]
pub struct HoldingsAttested {
    pub custodian: Pubkey,
    pub cap_units: u64,
    pub issued_units: u64,
}

#[event]
pub struct UnitsClaimed {
    pub round: u32,
    pub owner: Pubkey,
    pub units: u64,
    pub issued_units: u64,
    pub cap_units: u64,
}

#[event]
pub struct UnitsTransferred {
    pub from: Pubkey,
    pub to: Pubkey,
    pub units: u64,
    pub holder_count: u32,
}

#[event]
pub struct ReportSubmitted {
    pub asset_id: u32,
    pub period: u32,
    pub hash: [u8; 32],
}

#[event]
pub struct UnitsPledged {
    pub owner: Pubkey,
    pub lender: Pubkey,
    pub units: u64,
    pub due: i64,
    pub lent_usdc: u64,
    pub repay_usdc: u64,
}

#[event]
pub struct PledgeEnded {
    pub owner: Pubkey,
    pub lender: Pubkey,
    pub units: u64,
    pub foreclosed: bool,
    pub repaid_usdc: u64,
}

#[event]
pub struct Distributed {
    pub asset_id: u32,
    pub period: u32,
    pub amount_usdc: u64,
    pub reported: bool,
    pub report_hash: [u8; 32],
    pub acc_per_unit: u128,
}

#[event]
pub struct DistributionClaimed {
    pub owner: Pubkey,
    pub amount_usdc: u64,
}
