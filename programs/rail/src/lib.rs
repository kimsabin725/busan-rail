pub mod constants;
pub mod error;
pub mod instructions;
pub mod state;

use anchor_lang::prelude::*;

pub use constants::*;
pub use instructions::*;
pub use state::*;

declare_id!("G3QJ3KmrbY97mgg8t7SGwSYYz9MAQ9L7ARwMxBuh5tzk");

#[program]
pub mod rail {
    use super::*;

    #[allow(clippy::too_many_arguments)]
    pub fn initialize(
        ctx: Context<Initialize>,
        unit_price: u64,
        max_holders: u32,
        max_units_per_holder: u64,
        verifier: Pubkey,
        custodian: Pubkey,
        reporter: Pubkey,
    ) -> Result<()> {
        instructions::handle_initialize(ctx, unit_price, max_holders, max_units_per_holder, verifier, custodian, reporter)
    }

    pub fn approve_investor(ctx: Context<ApproveInvestor>, jurisdiction: u16) -> Result<()> {
        instructions::handle_approve_investor(ctx, jurisdiction)
    }

    pub fn revoke_investor(ctx: Context<RevokeInvestor>) -> Result<()> {
        instructions::handle_revoke_investor(ctx)
    }

    pub fn open_offering(ctx: Context<OpenOffering>, target: u64, deadline: i64) -> Result<()> {
        instructions::handle_open_offering(ctx, target, deadline)
    }

    pub fn subscribe(ctx: Context<Subscribe>, amount: u64) -> Result<()> {
        instructions::handle_subscribe(ctx, amount)
    }

    pub fn close_offering(ctx: Context<CloseOffering>) -> Result<()> {
        instructions::handle_close_offering(ctx)
    }

    pub fn refund(ctx: Context<Refund>) -> Result<()> {
        instructions::handle_refund(ctx)
    }

    pub fn attest_holdings(ctx: Context<AttestHoldings>, cap_units: u64) -> Result<()> {
        instructions::handle_attest_holdings(ctx, cap_units)
    }

    pub fn claim_units(ctx: Context<ClaimUnits>) -> Result<()> {
        instructions::handle_claim_units(ctx)
    }

    pub fn transfer_units(ctx: Context<TransferUnits>, units: u64) -> Result<()> {
        instructions::handle_transfer_units(ctx, units)
    }

    pub fn pledge_units(ctx: Context<PledgeUnits>, units: u64, due: i64, lent: u64, repay: u64) -> Result<()> {
        instructions::handle_pledge_units(ctx, units, due, lent, repay)
    }

    pub fn repay_pledge(ctx: Context<RepayPledge>) -> Result<()> {
        instructions::handle_repay_pledge(ctx)
    }

    pub fn release_pledge(ctx: Context<ReleasePledge>) -> Result<()> {
        instructions::handle_release_pledge(ctx)
    }

    pub fn foreclose_pledge(ctx: Context<ForeclosePledge>) -> Result<()> {
        instructions::handle_foreclose_pledge(ctx)
    }

    pub fn add_asset(ctx: Context<AddAsset>, name: String, kind: AssetKind) -> Result<()> {
        instructions::handle_add_asset(ctx, name, kind)
    }

    pub fn submit_report(ctx: Context<SubmitReport>, asset_id: u32, period: u32, hash: [u8; 32]) -> Result<()> {
        instructions::handle_submit_report(ctx, asset_id, period, hash)
    }

    pub fn deposit_distribution(ctx: Context<DepositDistribution>, asset_id: u32, period: u32, amount: u64) -> Result<()> {
        instructions::handle_deposit_distribution(ctx, asset_id, period, amount)
    }

    pub fn claim_distribution(ctx: Context<ClaimDistribution>) -> Result<()> {
        instructions::handle_claim_distribution(ctx)
    }

    pub fn withdraw_proceeds(ctx: Context<WithdrawProceeds>, amount: u64) -> Result<()> {
        instructions::handle_withdraw_proceeds(ctx, amount)
    }
}
