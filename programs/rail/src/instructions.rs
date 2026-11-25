use anchor_lang::prelude::*;
use anchor_lang::system_program::{
    allocate, assign, create_account, transfer as sys_transfer, Allocate, Assign, CreateAccount, Transfer as SysTransfer,
};
use anchor_lang::ProgramData;
use anchor_spl::compat::spl_token_2022_interface::{extension::ExtensionType, state::AccountState};
use anchor_spl::associated_token::get_associated_token_address;
use anchor_spl::token::{self, Mint, Token, TokenAccount, TransferChecked};
use anchor_spl::token_2022::{self, Approve, FreezeAccount, InitializeMint2, MintTo, ThawAccount, Token2022};
use anchor_spl::token_2022_extensions::default_account_state::{default_account_state_initialize, DefaultAccountStateInitialize};
use anchor_spl::token_interface::{find_mint_account_size, Mint as MintIf, TokenAccount as TokenAccountIf};

use crate::constants::*;
use crate::error::ErrorCode;
use crate::program::Rail;
use crate::state::*;

macro_rules! config_seeds {
    ($cfg:expr) => {
        &[&[CONFIG_SEED, &[$cfg.bump]][..]]
    };
}

fn vault_transfer<'info>(
    token_program: &Program<'info, Token>,
    from: &Account<'info, TokenAccount>,
    mint: &Account<'info, Mint>,
    to: AccountInfo<'info>,
    config: &Account<'info, Config>,
    amount: u64,
) -> Result<()> {
    if amount == 0 {
        return Ok(());
    }
    token::transfer_checked(
        CpiContext::new_with_signer(
            token_program.key(),
            TransferChecked { from: from.to_account_info(), mint: mint.to_account_info(), to, authority: config.to_account_info() },
            config_seeds!(config),
        ),
        amount,
        mint.decimals,
    )
}

fn accrued(units: u64, acc: u128, last_acc: u128) -> Result<u64> {
    let delta = acc.checked_sub(last_acc).ok_or(error!(ErrorCode::Overflow))?;
    ((units as u128).checked_mul(delta).ok_or(error!(ErrorCode::Overflow))? / ACC_SCALE).try_into().map_err(|_| error!(ErrorCode::Overflow))
}

fn checkpoint(inv: &mut Investor, acc: u128) -> Result<()> {
    let owed = accrued(inv.units, acc, inv.last_acc)?;
    inv.pending = inv.pending.checked_add(owed).ok_or(error!(ErrorCode::Overflow))?;
    inv.last_acc = acc;
    Ok(())
}

fn thaw<'info>(t22: &Program<'info, Token2022>, account: AccountInfo<'info>, mint: AccountInfo<'info>, config: &Account<'info, Config>) -> Result<()> {
    token_2022::thaw_account(CpiContext::new_with_signer(
        t22.key(),
        ThawAccount { account, mint, authority: config.to_account_info() },
        config_seeds!(config),
    ))
}

fn freeze<'info>(t22: &Program<'info, Token2022>, account: AccountInfo<'info>, mint: AccountInfo<'info>, config: &Account<'info, Config>) -> Result<()> {
    token_2022::freeze_account(CpiContext::new_with_signer(
        t22.key(),
        FreezeAccount { account, mint, authority: config.to_account_info() },
        config_seeds!(config),
    ))
}

fn pledged_units(pledge: &AccountInfo) -> Result<u64> {
    if pledge.owner != &crate::ID || pledge.data_is_empty() {
        return Ok(0);
    }
    Ok(Pledge::try_deserialize(&mut &pledge.try_borrow_data()?[..])?.units)
}

fn open_loans(lending: &AccountInfo) -> Result<u64> {
    if lending.owner != &crate::ID || lending.data_is_empty() {
        return Ok(0);
    }
    Ok(Lending::try_deserialize(&mut &lending.try_borrow_data()?[..])?.open as u64)
}

fn close_loan(lending: &mut Lending) {
    lending.open = lending.open.saturating_sub(1);
}

fn move_units(cfg: &mut Config, from: &mut Investor, to: &mut Investor, units: u64, locked: u64) -> Result<()> {
    require!(from.units >= units, ErrorCode::InsufficientUnits);
    require!(from.units - units >= locked, ErrorCode::UnitsPledged);
    let to_held = to.units.checked_add(units).ok_or(error!(ErrorCode::Overflow))?;
    require!(to_held <= cfg.max_units_per_holder, ErrorCode::HolderLimitExceeded);
    let leaves = from.units == units;
    let joins = to.units == 0;
    if joins && !leaves {
        require!(cfg.holder_count < cfg.max_holders, ErrorCode::TooManyHolders);
        cfg.holder_count += 1;
    } else if leaves && !joins {
        cfg.holder_count -= 1;
    }
    checkpoint(from, cfg.acc_per_unit)?;
    checkpoint(to, cfg.acc_per_unit)?;
    from.units -= units;
    to.units = to_held;
    Ok(())
}

#[derive(Accounts)]
pub struct Initialize<'info> {
    #[account(mut)]
    pub issuer: Signer<'info>,
    #[account(constraint = program.programdata_address()? == Some(program_data.key()) @ ErrorCode::NotUpgradeAuthority)]
    pub program: Program<'info, Rail>,
    #[account(constraint = program_data.upgrade_authority_address == Some(issuer.key()) @ ErrorCode::NotUpgradeAuthority)]
    pub program_data: Account<'info, ProgramData>,
    #[account(init, payer = issuer, space = 8 + Config::INIT_SPACE, seeds = [CONFIG_SEED], bump)]
    pub config: Account<'info, Config>,
    #[account(mint::decimals = 6)]
    pub usdc_mint: Account<'info, Mint>,
    /// CHECK: created in the handler; address fixed by seeds.
    #[account(mut, seeds = [SHARE_MINT_SEED], bump)]
    pub share_mint: UncheckedAccount<'info>,
    #[account(init, payer = issuer, seeds = [USDC_VAULT_SEED], bump, token::mint = usdc_mint, token::authority = config, token::token_program = token_program)]
    pub usdc_vault: Account<'info, TokenAccount>,
    #[account(init, payer = issuer, seeds = [DIST_VAULT_SEED], bump, token::mint = usdc_mint, token::authority = config, token::token_program = token_program)]
    pub dist_vault: Account<'info, TokenAccount>,
    pub token_program: Program<'info, Token>,
    pub token_2022_program: Program<'info, Token2022>,
    pub system_program: Program<'info, System>,
}

pub fn handle_initialize(
    ctx: Context<Initialize>,
    unit_price: u64,
    max_holders: u32,
    max_units_per_holder: u64,
    verifier: Pubkey,
    custodian: Pubkey,
    reporter: Pubkey,
) -> Result<()> {
    require!(unit_price > 0 && max_holders > 0 && max_units_per_holder > 0, ErrorCode::BadAmount);
    let roles = [ctx.accounts.issuer.key(), verifier, custodian, reporter];
    for i in 0..roles.len() {
        for j in (i + 1)..roles.len() {
            require_keys_neq!(roles[i], roles[j], ErrorCode::RolesMustDiffer);
        }
    }
    let cfg = &mut ctx.accounts.config;
    cfg.issuer = ctx.accounts.issuer.key();
    cfg.verifier = verifier;
    cfg.custodian = custodian;
    cfg.reporter = reporter;
    cfg.usdc_mint = ctx.accounts.usdc_mint.key();
    cfg.share_mint = ctx.accounts.share_mint.key();
    cfg.unit_price = unit_price;
    cfg.cap_units = 0;
    cfg.issued_units = 0;
    cfg.max_holders = max_holders;
    cfg.max_units_per_holder = max_units_per_holder;
    cfg.holder_count = 0;
    cfg.acc_per_unit = 0;
    cfg.current_round = 0;
    cfg.round_open = false;
    cfg.proceeds_available = 0;
    cfg.asset_count = 0;
    cfg.bump = ctx.bumps.config;
    cfg.share_mint_bump = ctx.bumps.share_mint;

    let space = find_mint_account_size(Some(&vec![ExtensionType::DefaultAccountState]))?;
    let need = Rent::get()?.minimum_balance(space);
    let mint_seeds: &[&[&[u8]]] = &[&[SHARE_MINT_SEED, &[ctx.bumps.share_mint]]];
    let sys = ctx.accounts.system_program.key();
    let t22 = ctx.accounts.token_2022_program.key();
    let mint_ai = ctx.accounts.share_mint.to_account_info();
    let have = mint_ai.lamports();
    if have == 0 {
        create_account(
            CpiContext::new_with_signer(sys, CreateAccount { from: ctx.accounts.issuer.to_account_info(), to: mint_ai.clone() }, mint_seeds),
            need,
            space as u64,
            &t22,
        )?;
    } else {
        if have < need {
            sys_transfer(CpiContext::new(sys, SysTransfer { from: ctx.accounts.issuer.to_account_info(), to: mint_ai.clone() }), need - have)?;
        }
        allocate(CpiContext::new_with_signer(sys, Allocate { account_to_allocate: mint_ai.clone() }, mint_seeds), space as u64)?;
        assign(CpiContext::new_with_signer(sys, Assign { account_to_assign: mint_ai.clone() }, mint_seeds), &t22)?;
    }
    default_account_state_initialize(
        CpiContext::new(t22, DefaultAccountStateInitialize { token_program_id: ctx.accounts.token_2022_program.to_account_info(), mint: mint_ai.clone() }),
        &AccountState::Frozen,
    )?;
    let cfg_key = ctx.accounts.config.key();
    token_2022::initialize_mint2(CpiContext::new(t22, InitializeMint2 { mint: mint_ai }), 0, &cfg_key, Some(&cfg_key))?;
    Ok(())
}

#[derive(Accounts)]
pub struct ApproveInvestor<'info> {
    #[account(mut, address = config.verifier @ ErrorCode::NotVerifier)]
    pub verifier: Signer<'info>,
    #[account(seeds = [CONFIG_SEED], bump = config.bump)]
    pub config: Account<'info, Config>,
    /// CHECK: the investor's wallet; used only as a seed and stored key.
    pub wallet: UncheckedAccount<'info>,
    #[account(init_if_needed, payer = verifier, space = 8 + Investor::INIT_SPACE, seeds = [INVESTOR_SEED, wallet.key().as_ref()], bump)]
    pub investor: Account<'info, Investor>,
    pub system_program: Program<'info, System>,
}

pub fn handle_approve_investor(ctx: Context<ApproveInvestor>, jurisdiction: u16) -> Result<()> {
    require!(jurisdiction != 0, ErrorCode::BadJurisdiction);
    require!(!BLOCKED_JURISDICTIONS.contains(&jurisdiction), ErrorCode::BlockedJurisdiction);
    let inv = &mut ctx.accounts.investor;
    if inv.owner == Pubkey::default() {
        inv.owner = ctx.accounts.wallet.key();
        inv.units = 0;
        inv.last_acc = ctx.accounts.config.acc_per_unit;
        inv.pending = 0;
        inv.claimed = 0;
        inv.bump = ctx.bumps.investor;
    }
    inv.jurisdiction = jurisdiction;
    inv.eligible = true;
    emit!(InvestorApproved { owner: inv.owner, jurisdiction });
    Ok(())
}

#[derive(Accounts)]
pub struct RevokeInvestor<'info> {
    #[account(address = config.verifier @ ErrorCode::NotVerifier)]
    pub verifier: Signer<'info>,
    #[account(seeds = [CONFIG_SEED], bump = config.bump)]
    pub config: Account<'info, Config>,
    #[account(mut, seeds = [INVESTOR_SEED, investor.owner.as_ref()], bump = investor.bump)]
    pub investor: Account<'info, Investor>,
}

pub fn handle_revoke_investor(ctx: Context<RevokeInvestor>) -> Result<()> {
    ctx.accounts.investor.eligible = false;
    Ok(())
}

#[derive(Accounts)]
pub struct OpenOffering<'info> {
    #[account(mut, address = config.issuer @ ErrorCode::NotIssuer)]
    pub issuer: Signer<'info>,
    #[account(mut, seeds = [CONFIG_SEED], bump = config.bump)]
    pub config: Account<'info, Config>,
    #[account(init, payer = issuer, space = 8 + Offering::INIT_SPACE, seeds = [OFFERING_SEED, (config.current_round + 1).to_le_bytes().as_ref()], bump)]
    pub offering: Account<'info, Offering>,
    pub system_program: Program<'info, System>,
}

pub fn handle_open_offering(ctx: Context<OpenOffering>, target: u64, deadline: i64) -> Result<()> {
    let cfg = &mut ctx.accounts.config;
    require!(!cfg.round_open, ErrorCode::OfferingAlreadyOpen);
    require!(target > 0 && target % cfg.unit_price == 0, ErrorCode::BadAmount);
    let now = Clock::get()?.unix_timestamp;
    require!(deadline > now, ErrorCode::BadDeadline);
    require!(deadline <= now + MAX_OFFERING_SECS, ErrorCode::DeadlineTooFar);
    cfg.current_round += 1;
    cfg.round_open = true;
    let o = &mut ctx.accounts.offering;
    o.round = cfg.current_round;
    o.target = target;
    o.deadline = deadline;
    o.raised = 0;
    o.status = OfferingStatus::Open;
    o.closed_at = 0;
    o.bump = ctx.bumps.offering;
    Ok(())
}

#[derive(Accounts)]
pub struct Subscribe<'info> {
    #[account(mut)]
    pub owner: Signer<'info>,
    #[account(seeds = [CONFIG_SEED], bump = config.bump)]
    pub config: Account<'info, Config>,
    #[account(seeds = [INVESTOR_SEED, owner.key().as_ref()], bump = investor.bump, constraint = investor.eligible @ ErrorCode::NotEligible)]
    pub investor: Account<'info, Investor>,
    #[account(mut, seeds = [OFFERING_SEED, offering.round.to_le_bytes().as_ref()], bump = offering.bump)]
    pub offering: Account<'info, Offering>,
    #[account(init_if_needed, payer = owner, space = 8 + Subscription::INIT_SPACE, seeds = [SUBSCRIPTION_SEED, offering.round.to_le_bytes().as_ref(), owner.key().as_ref()], bump)]
    pub subscription: Account<'info, Subscription>,
    #[account(address = config.usdc_mint @ ErrorCode::ConfigMismatch)]
    pub usdc_mint: Account<'info, Mint>,
    #[account(mut, token::mint = usdc_mint, token::authority = owner)]
    pub owner_usdc: Account<'info, TokenAccount>,
    #[account(mut, seeds = [USDC_VAULT_SEED], bump)]
    pub usdc_vault: Account<'info, TokenAccount>,
    pub token_program: Program<'info, Token>,
    pub system_program: Program<'info, System>,
}

pub fn handle_subscribe(ctx: Context<Subscribe>, amount: u64) -> Result<()> {
    require!(amount > 0 && amount % ctx.accounts.config.unit_price == 0, ErrorCode::BadAmount);
    require!(ctx.accounts.offering.status == OfferingStatus::Open, ErrorCode::OfferingNotOpen);
    require!(Clock::get()?.unix_timestamp <= ctx.accounts.offering.deadline, ErrorCode::OfferingExpired);
    token::transfer_checked(
        CpiContext::new(
            ctx.accounts.token_program.key(),
            TransferChecked {
                from: ctx.accounts.owner_usdc.to_account_info(),
                mint: ctx.accounts.usdc_mint.to_account_info(),
                to: ctx.accounts.usdc_vault.to_account_info(),
                authority: ctx.accounts.owner.to_account_info(),
            },
        ),
        amount,
        ctx.accounts.usdc_mint.decimals,
    )?;
    let o = &mut ctx.accounts.offering;
    o.raised = o.raised.checked_add(amount).ok_or(error!(ErrorCode::Overflow))?;
    require!(o.raised <= o.target, ErrorCode::Oversubscribed);
    let s = &mut ctx.accounts.subscription;
    if s.owner == Pubkey::default() {
        s.round = o.round;
        s.owner = ctx.accounts.owner.key();
        s.amount = 0;
        s.settled = false;
        s.bump = ctx.bumps.subscription;
    }
    s.amount = s.amount.checked_add(amount).ok_or(error!(ErrorCode::Overflow))?;
    let would_hold = ctx.accounts.investor.units.checked_add(s.amount / ctx.accounts.config.unit_price).ok_or(error!(ErrorCode::Overflow))?;
    require!(would_hold <= ctx.accounts.config.max_units_per_holder, ErrorCode::HolderLimitExceeded);
    emit!(Subscribed { round: o.round, owner: s.owner, amount_usdc: amount, raised_usdc: o.raised });
    Ok(())
}

#[derive(Accounts)]
pub struct CloseOffering<'info> {
    pub caller: Signer<'info>,
    #[account(mut, seeds = [CONFIG_SEED], bump = config.bump)]
    pub config: Account<'info, Config>,
    #[account(mut, seeds = [OFFERING_SEED, offering.round.to_le_bytes().as_ref()], bump = offering.bump)]
    pub offering: Account<'info, Offering>,
}

pub fn handle_close_offering(ctx: Context<CloseOffering>) -> Result<()> {
    let o = &mut ctx.accounts.offering;
    require!(o.status == OfferingStatus::Open, ErrorCode::OfferingNotOpen);
    let past = Clock::get()?.unix_timestamp > o.deadline;
    let reached = o.raised >= o.target;
    require!(past || reached, ErrorCode::OfferingStillRunning);
    ctx.accounts.config.round_open = false;
    o.closed_at = Clock::get()?.unix_timestamp;
    o.status = if reached { OfferingStatus::Succeeded } else { OfferingStatus::Failed };
    emit!(OfferingClosed { round: o.round, raised_usdc: o.raised, target_usdc: o.target, succeeded: reached });
    Ok(())
}

#[derive(Accounts)]
pub struct Refund<'info> {
    pub caller: Signer<'info>,
    #[account(seeds = [CONFIG_SEED], bump = config.bump)]
    pub config: Account<'info, Config>,
    #[account(mut, seeds = [OFFERING_SEED, offering.round.to_le_bytes().as_ref()], bump = offering.bump)]
    pub offering: Account<'info, Offering>,
    #[account(mut, seeds = [SUBSCRIPTION_SEED, offering.round.to_le_bytes().as_ref(), subscription.owner.as_ref()], bump = subscription.bump)]
    pub subscription: Account<'info, Subscription>,
    #[account(seeds = [INVESTOR_SEED, subscription.owner.as_ref()], bump = investor.bump)]
    pub investor: Account<'info, Investor>,
    #[account(address = config.usdc_mint @ ErrorCode::ConfigMismatch)]
    pub usdc_mint: Account<'info, Mint>,
    #[account(mut, token::mint = usdc_mint, token::authority = subscription.owner)]
    pub owner_usdc: Account<'info, TokenAccount>,
    #[account(mut, seeds = [USDC_VAULT_SEED], bump)]
    pub usdc_vault: Account<'info, TokenAccount>,
    pub token_program: Program<'info, Token>,
}

pub fn handle_refund(ctx: Context<Refund>) -> Result<()> {
    require!(!ctx.accounts.subscription.settled, ErrorCode::AlreadySettled);
    match ctx.accounts.offering.status {
        OfferingStatus::Failed => {}
        OfferingStatus::Succeeded => {
            let own = ctx.accounts.caller.key() == ctx.accounts.subscription.owner;
            let late = Clock::get()?.unix_timestamp > ctx.accounts.offering.closed_at.saturating_add(REFUND_GRACE_SECS);
            require!(own || (late && !ctx.accounts.investor.eligible), ErrorCode::RefundNotAllowed);
            let amount = ctx.accounts.subscription.amount;
            let o = &mut ctx.accounts.offering;
            o.raised = o.raised.saturating_sub(amount);
        }
        OfferingStatus::Open => return err!(ErrorCode::OfferingNotFailed),
    }
    let amount = ctx.accounts.subscription.amount;
    {
        let a = &ctx.accounts;
        vault_transfer(&a.token_program, &a.usdc_vault, &a.usdc_mint, a.owner_usdc.to_account_info(), &a.config, amount)?;
    }
    let s = &mut ctx.accounts.subscription;
    s.settled = true;
    emit!(Refunded { round: s.round, owner: s.owner, caller: ctx.accounts.caller.key(), amount_usdc: amount });
    Ok(())
}

#[derive(Accounts)]
pub struct AttestHoldings<'info> {
    #[account(address = config.custodian @ ErrorCode::NotCustodian)]
    pub custodian: Signer<'info>,
    #[account(mut, seeds = [CONFIG_SEED], bump = config.bump)]
    pub config: Account<'info, Config>,
}

pub fn handle_attest_holdings(ctx: Context<AttestHoldings>, cap_units: u64) -> Result<()> {
    let cfg = &mut ctx.accounts.config;
    require!(cap_units >= cfg.issued_units, ErrorCode::CapBelowIssued);
    cfg.cap_units = cap_units;
    emit!(HoldingsAttested { custodian: ctx.accounts.custodian.key(), cap_units, issued_units: cfg.issued_units });
    Ok(())
}

#[derive(Accounts)]
pub struct ClaimUnits<'info> {
    pub owner: Signer<'info>,
    #[account(mut, seeds = [CONFIG_SEED], bump = config.bump)]
    pub config: Account<'info, Config>,
    #[account(mut, seeds = [INVESTOR_SEED, owner.key().as_ref()], bump = investor.bump, constraint = investor.eligible @ ErrorCode::NotEligible)]
    pub investor: Account<'info, Investor>,
    #[account(seeds = [OFFERING_SEED, offering.round.to_le_bytes().as_ref()], bump = offering.bump)]
    pub offering: Account<'info, Offering>,
    #[account(mut, seeds = [SUBSCRIPTION_SEED, offering.round.to_le_bytes().as_ref(), owner.key().as_ref()], bump = subscription.bump)]
    pub subscription: Account<'info, Subscription>,
    #[account(mut, address = config.share_mint @ ErrorCode::ConfigMismatch, mint::token_program = token_2022_program)]
    pub share_mint: InterfaceAccount<'info, MintIf>,
    #[account(mut, associated_token::mint = share_mint, associated_token::authority = owner, associated_token::token_program = token_2022_program)]
    pub owner_shares: InterfaceAccount<'info, TokenAccountIf>,
    pub token_2022_program: Program<'info, Token2022>,
}

pub fn handle_claim_units(ctx: Context<ClaimUnits>) -> Result<()> {
    require!(ctx.accounts.offering.status == OfferingStatus::Succeeded, ErrorCode::OfferingNotSucceeded);
    require!(!ctx.accounts.subscription.settled, ErrorCode::AlreadySettled);
    let units = ctx.accounts.subscription.amount / ctx.accounts.config.unit_price;
    require!(units > 0, ErrorCode::BadAmount);
    {
        let cfg = &mut ctx.accounts.config;
        let issued = cfg.issued_units.checked_add(units).ok_or(error!(ErrorCode::Overflow))?;
        require!(issued <= cfg.cap_units, ErrorCode::CapExceeded);
        let inv = &mut ctx.accounts.investor;
        let held = inv.units.checked_add(units).ok_or(error!(ErrorCode::Overflow))?;
        require!(held <= cfg.max_units_per_holder, ErrorCode::HolderLimitExceeded);
        if inv.units == 0 {
            require!(cfg.holder_count < cfg.max_holders, ErrorCode::TooManyHolders);
            cfg.holder_count += 1;
        }
        checkpoint(inv, cfg.acc_per_unit)?;
        inv.units = held;
        cfg.issued_units = issued;
        let paid = units.checked_mul(cfg.unit_price).ok_or(error!(ErrorCode::Overflow))?;
        cfg.proceeds_available = cfg.proceeds_available.checked_add(paid).ok_or(error!(ErrorCode::Overflow))?;
    }
    let a = &ctx.accounts;
    let acct = a.owner_shares.to_account_info();
    let mint = a.share_mint.to_account_info();
    thaw(&a.token_2022_program, acct.clone(), mint.clone(), &a.config)?;
    token_2022::mint_to(
        CpiContext::new_with_signer(
            a.token_2022_program.key(),
            MintTo { mint: mint.clone(), to: acct.clone(), authority: a.config.to_account_info() },
            config_seeds!(a.config),
        ),
        units,
    )?;
    freeze(&a.token_2022_program, acct, mint, &a.config)?;
    let (round, owner, issued, cap) = (a.offering.round, a.owner.key(), a.config.issued_units, a.config.cap_units);
    ctx.accounts.subscription.settled = true;
    emit!(UnitsClaimed { round, owner, units, issued_units: issued, cap_units: cap });
    Ok(())
}

#[derive(Accounts)]
pub struct TransferUnits<'info> {
    pub owner: Signer<'info>,
    #[account(mut, seeds = [CONFIG_SEED], bump = config.bump)]
    pub config: Account<'info, Config>,
    #[account(mut, seeds = [INVESTOR_SEED, owner.key().as_ref()], bump = from_investor.bump)]
    pub from_investor: Account<'info, Investor>,
    #[account(constraint = to_owner.key() != owner.key() @ ErrorCode::SameAccount)]
    pub to_owner: Signer<'info>,
    #[account(mut, seeds = [INVESTOR_SEED, to_owner.key().as_ref()], bump = to_investor.bump, constraint = to_investor.eligible @ ErrorCode::NotEligible)]
    pub to_investor: Account<'info, Investor>,
    #[account(address = config.share_mint @ ErrorCode::ConfigMismatch, mint::token_program = token_2022_program)]
    pub share_mint: InterfaceAccount<'info, MintIf>,
    #[account(mut, associated_token::mint = share_mint, associated_token::authority = owner, associated_token::token_program = token_2022_program)]
    pub from_shares: InterfaceAccount<'info, TokenAccountIf>,
    #[account(mut, associated_token::mint = share_mint, associated_token::authority = to_investor.owner, associated_token::token_program = token_2022_program)]
    pub to_shares: InterfaceAccount<'info, TokenAccountIf>,
    /// CHECK: address fixed by seeds; empty when the sender has no pledge.
    #[account(seeds = [PLEDGE_SEED, owner.key().as_ref()], bump)]
    pub from_pledge: UncheckedAccount<'info>,
    /// CHECK: address fixed by seeds; empty when the sender has never lent.
    #[account(seeds = [LENDING_SEED, owner.key().as_ref()], bump)]
    pub from_lending: UncheckedAccount<'info>,
    pub token_2022_program: Program<'info, Token2022>,
}

pub fn handle_transfer_units(ctx: Context<TransferUnits>, units: u64) -> Result<()> {
    require!(units > 0, ErrorCode::BadAmount);
    let pledged = pledged_units(&ctx.accounts.from_pledge)?;
    let keep = if open_loans(&ctx.accounts.from_lending)? > 0 { 1 } else { 0 };
    let from = &ctx.accounts.from_investor;
    require!(keep == 0 || from.units < units || from.units - units >= pledged + keep, ErrorCode::LenderKeepsOne);
    move_units(&mut ctx.accounts.config, &mut ctx.accounts.from_investor, &mut ctx.accounts.to_investor, units, pledged)?;
    let a = &ctx.accounts;
    let mint = a.share_mint.to_account_info();
    let (from_ai, to_ai) = (a.from_shares.to_account_info(), a.to_shares.to_account_info());
    thaw(&a.token_2022_program, from_ai.clone(), mint.clone(), &a.config)?;
    thaw(&a.token_2022_program, to_ai.clone(), mint.clone(), &a.config)?;
    token_2022::transfer_checked(
        CpiContext::new(
            a.token_2022_program.key(),
            token_2022::TransferChecked { from: from_ai.clone(), mint: mint.clone(), to: to_ai.clone(), authority: a.owner.to_account_info() },
        ),
        units,
        0,
    )?;
    freeze(&a.token_2022_program, from_ai, mint.clone(), &a.config)?;
    freeze(&a.token_2022_program, to_ai, mint, &a.config)?;
    emit!(UnitsTransferred { from: a.owner.key(), to: a.to_investor.owner, units, holder_count: a.config.holder_count });
    Ok(())
}

#[derive(Accounts)]
pub struct PledgeUnits<'info> {
    #[account(mut)]
    pub owner: Signer<'info>,
    #[account(seeds = [CONFIG_SEED], bump = config.bump)]
    pub config: Account<'info, Config>,
    #[account(seeds = [INVESTOR_SEED, owner.key().as_ref()], bump = investor.bump, constraint = investor.eligible @ ErrorCode::NotEligible)]
    pub investor: Account<'info, Investor>,
    #[account(constraint = lender.key() != owner.key() @ ErrorCode::SameAccount)]
    pub lender: Signer<'info>,
    #[account(seeds = [INVESTOR_SEED, lender.key().as_ref()], bump = lender_investor.bump, constraint = lender_investor.eligible @ ErrorCode::NotEligible, constraint = lender_investor.units > 0 @ ErrorCode::LenderMustHold)]
    pub lender_investor: Account<'info, Investor>,
    #[account(init, payer = owner, space = 8 + Pledge::INIT_SPACE, seeds = [PLEDGE_SEED, owner.key().as_ref()], bump)]
    pub pledge: Account<'info, Pledge>,
    #[account(init_if_needed, payer = owner, space = 8 + Lending::INIT_SPACE, seeds = [LENDING_SEED, lender.key().as_ref()], bump)]
    pub lending: Account<'info, Lending>,
    /// CHECK: address fixed by seeds; empty when the lender has no pledge of its own.
    #[account(seeds = [PLEDGE_SEED, lender.key().as_ref()], bump)]
    pub lender_pledge: UncheckedAccount<'info>,
    /// CHECK: address fixed by seeds; empty when the borrower has never lent.
    #[account(seeds = [LENDING_SEED, owner.key().as_ref()], bump)]
    pub owner_lending: UncheckedAccount<'info>,
    #[account(address = config.share_mint @ ErrorCode::ConfigMismatch, mint::token_program = token_2022_program)]
    pub share_mint: InterfaceAccount<'info, MintIf>,
    #[account(mut, associated_token::mint = share_mint, associated_token::authority = owner, associated_token::token_program = token_2022_program)]
    pub owner_shares: InterfaceAccount<'info, TokenAccountIf>,
    #[account(address = config.usdc_mint @ ErrorCode::ConfigMismatch)]
    pub usdc_mint: Account<'info, Mint>,
    #[account(mut, token::mint = usdc_mint, token::authority = lender)]
    pub lender_usdc: Account<'info, TokenAccount>,
    #[account(mut, token::mint = usdc_mint, token::authority = owner)]
    pub owner_usdc: Account<'info, TokenAccount>,
    pub token_program: Program<'info, Token>,
    pub token_2022_program: Program<'info, Token2022>,
    pub system_program: Program<'info, System>,
}

pub fn handle_pledge_units(ctx: Context<PledgeUnits>, units: u64, due: i64, lent: u64, repay: u64) -> Result<()> {
    require!(units > 0 && lent > 0 && repay >= lent, ErrorCode::BadAmount);
    require!(ctx.accounts.investor.units >= units, ErrorCode::InsufficientUnits);
    // Anyone with open loans keeps one unit outside every pledge, so taking
    // a pledge never leaves a lender with zero units.
    if open_loans(&ctx.accounts.owner_lending)? > 0 {
        require!(ctx.accounts.investor.units > units, ErrorCode::LenderKeepsOne);
    }
    require!(ctx.accounts.lender_investor.units > pledged_units(&ctx.accounts.lender_pledge)?, ErrorCode::LenderKeepsOne);
    let now = Clock::get()?.unix_timestamp;
    require!(due > now, ErrorCode::BadDeadline);
    require!(due <= now + MAX_PLEDGE_SECS, ErrorCode::DeadlineTooFar);
    let lender_held = ctx.accounts.lender_investor.units.checked_add(units).ok_or(error!(ErrorCode::Overflow))?;
    require!(lender_held <= ctx.accounts.config.max_units_per_holder, ErrorCode::HolderLimitExceeded);
    let (owner, lender) = (ctx.accounts.owner.key(), ctx.accounts.lender.key());
    let p = &mut ctx.accounts.pledge;
    p.owner = owner;
    p.lender = lender;
    p.units = units;
    p.due = due;
    p.lent = lent;
    p.repay = repay;
    p.bump = ctx.bumps.pledge;
    let l = &mut ctx.accounts.lending;
    l.lender = lender;
    l.open = l.open.checked_add(1).ok_or(error!(ErrorCode::Overflow))?;
    l.bump = ctx.bumps.lending;
    let a = &ctx.accounts;
    let (acct, mint) = (a.owner_shares.to_account_info(), a.share_mint.to_account_info());
    thaw(&a.token_2022_program, acct.clone(), mint.clone(), &a.config)?;
    token_2022::approve(
        CpiContext::new(a.token_2022_program.key(), Approve { to: acct.clone(), delegate: a.config.to_account_info(), authority: a.owner.to_account_info() }),
        units,
    )?;
    freeze(&a.token_2022_program, acct, mint, &a.config)?;
    token::transfer_checked(
        CpiContext::new(
            a.token_program.key(),
            TransferChecked { from: a.lender_usdc.to_account_info(), mint: a.usdc_mint.to_account_info(), to: a.owner_usdc.to_account_info(), authority: a.lender.to_account_info() },
        ),
        lent,
        a.usdc_mint.decimals,
    )?;
    emit!(UnitsPledged { owner, lender, units, due, lent_usdc: lent, repay_usdc: repay });
    Ok(())
}

#[derive(Accounts)]
pub struct ReleasePledge<'info> {
    pub caller: Signer<'info>,
    #[account(mut, close = owner, seeds = [PLEDGE_SEED, pledge.owner.as_ref()], bump = pledge.bump, has_one = owner)]
    pub pledge: Account<'info, Pledge>,
    /// CHECK: the pledgor's wallet; receives the rent back.
    #[account(mut)]
    pub owner: UncheckedAccount<'info>,
    #[account(mut, seeds = [LENDING_SEED, pledge.lender.as_ref()], bump = lending.bump)]
    pub lending: Account<'info, Lending>,
}

pub fn handle_release_pledge(ctx: Context<ReleasePledge>) -> Result<()> {
    require_keys_eq!(ctx.accounts.caller.key(), ctx.accounts.pledge.lender, ErrorCode::NotLender);
    close_loan(&mut ctx.accounts.lending);
    let p = &ctx.accounts.pledge;
    emit!(PledgeEnded { owner: p.owner, lender: p.lender, units: p.units, foreclosed: false, repaid_usdc: 0 });
    Ok(())
}

#[derive(Accounts)]
pub struct RepayPledge<'info> {
    #[account(mut)]
    pub owner: Signer<'info>,
    #[account(seeds = [CONFIG_SEED], bump = config.bump)]
    pub config: Account<'info, Config>,
    #[account(mut, close = owner, seeds = [PLEDGE_SEED, owner.key().as_ref()], bump = pledge.bump, has_one = owner)]
    pub pledge: Account<'info, Pledge>,
    #[account(address = config.usdc_mint @ ErrorCode::ConfigMismatch)]
    pub usdc_mint: Account<'info, Mint>,
    #[account(mut, token::mint = usdc_mint, token::authority = owner)]
    pub owner_usdc: Account<'info, TokenAccount>,
    #[account(mut, token::mint = usdc_mint, constraint = lender_usdc.key() == get_associated_token_address(&pledge.lender, &usdc_mint.key()) @ ErrorCode::NotLender)]
    pub lender_usdc: Account<'info, TokenAccount>,
    #[account(mut, seeds = [LENDING_SEED, pledge.lender.as_ref()], bump = lending.bump)]
    pub lending: Account<'info, Lending>,
    pub token_program: Program<'info, Token>,
}

pub fn handle_repay_pledge(ctx: Context<RepayPledge>) -> Result<()> {
    close_loan(&mut ctx.accounts.lending);
    let a = &ctx.accounts;
    token::transfer_checked(
        CpiContext::new(
            a.token_program.key(),
            TransferChecked { from: a.owner_usdc.to_account_info(), mint: a.usdc_mint.to_account_info(), to: a.lender_usdc.to_account_info(), authority: a.owner.to_account_info() },
        ),
        a.pledge.repay,
        a.usdc_mint.decimals,
    )?;
    emit!(PledgeEnded { owner: a.pledge.owner, lender: a.pledge.lender, units: a.pledge.units, foreclosed: false, repaid_usdc: a.pledge.repay });
    Ok(())
}

#[derive(Accounts)]
pub struct ForeclosePledge<'info> {
    pub lender: Signer<'info>,
    #[account(mut, seeds = [CONFIG_SEED], bump = config.bump)]
    pub config: Account<'info, Config>,
    #[account(mut, close = owner, seeds = [PLEDGE_SEED, pledge.owner.as_ref()], bump = pledge.bump, has_one = lender @ ErrorCode::NotLender, has_one = owner)]
    pub pledge: Account<'info, Pledge>,
    /// CHECK: the pledgor's wallet; receives the rent back.
    #[account(mut)]
    pub owner: UncheckedAccount<'info>,
    #[account(mut, seeds = [INVESTOR_SEED, owner.key().as_ref()], bump = from_investor.bump)]
    pub from_investor: Account<'info, Investor>,
    #[account(mut, seeds = [INVESTOR_SEED, lender.key().as_ref()], bump = to_investor.bump, constraint = to_investor.eligible @ ErrorCode::NotEligible)]
    pub to_investor: Account<'info, Investor>,
    #[account(address = config.share_mint @ ErrorCode::ConfigMismatch, mint::token_program = token_2022_program)]
    pub share_mint: InterfaceAccount<'info, MintIf>,
    #[account(mut, associated_token::mint = share_mint, associated_token::authority = owner, associated_token::token_program = token_2022_program)]
    pub from_shares: InterfaceAccount<'info, TokenAccountIf>,
    #[account(mut, associated_token::mint = share_mint, associated_token::authority = lender, associated_token::token_program = token_2022_program)]
    pub to_shares: InterfaceAccount<'info, TokenAccountIf>,
    #[account(mut, seeds = [LENDING_SEED, pledge.lender.as_ref()], bump = lending.bump)]
    pub lending: Account<'info, Lending>,
    pub token_2022_program: Program<'info, Token2022>,
}

pub fn handle_foreclose_pledge(ctx: Context<ForeclosePledge>) -> Result<()> {
    require!(Clock::get()?.unix_timestamp > ctx.accounts.pledge.due, ErrorCode::PledgeNotDue);
    let units = ctx.accounts.pledge.units;
    close_loan(&mut ctx.accounts.lending);
    move_units(&mut ctx.accounts.config, &mut ctx.accounts.from_investor, &mut ctx.accounts.to_investor, units, 0)?;
    let a = &ctx.accounts;
    let mint = a.share_mint.to_account_info();
    let (from_ai, to_ai) = (a.from_shares.to_account_info(), a.to_shares.to_account_info());
    thaw(&a.token_2022_program, from_ai.clone(), mint.clone(), &a.config)?;
    thaw(&a.token_2022_program, to_ai.clone(), mint.clone(), &a.config)?;
    token_2022::transfer_checked(
        CpiContext::new_with_signer(
            a.token_2022_program.key(),
            token_2022::TransferChecked { from: from_ai.clone(), mint: mint.clone(), to: to_ai.clone(), authority: a.config.to_account_info() },
            config_seeds!(a.config),
        ),
        units,
        0,
    )?;
    freeze(&a.token_2022_program, from_ai, mint.clone(), &a.config)?;
    freeze(&a.token_2022_program, to_ai, mint, &a.config)?;
    emit!(PledgeEnded { owner: a.pledge.owner, lender: a.pledge.lender, units, foreclosed: true, repaid_usdc: 0 });
    Ok(())
}

#[derive(Accounts)]
pub struct AddAsset<'info> {
    #[account(mut, address = config.issuer @ ErrorCode::NotIssuer)]
    pub issuer: Signer<'info>,
    #[account(mut, seeds = [CONFIG_SEED], bump = config.bump)]
    pub config: Account<'info, Config>,
    #[account(init, payer = issuer, space = 8 + Asset::INIT_SPACE, seeds = [ASSET_SEED, (config.asset_count + 1).to_le_bytes().as_ref()], bump)]
    pub asset: Account<'info, Asset>,
    pub system_program: Program<'info, System>,
}

pub fn handle_add_asset(ctx: Context<AddAsset>, name: String, kind: AssetKind) -> Result<()> {
    require!(name.len() <= 32, ErrorCode::NameTooLong);
    let cfg = &mut ctx.accounts.config;
    cfg.asset_count += 1;
    let a = &mut ctx.accounts.asset;
    a.id = cfg.asset_count;
    a.name = name;
    a.kind = kind;
    a.added_at = Clock::get()?.unix_timestamp;
    a.bump = ctx.bumps.asset;
    Ok(())
}

#[derive(Accounts)]
#[instruction(asset_id: u32, period: u32)]
pub struct SubmitReport<'info> {
    #[account(mut, address = config.reporter @ ErrorCode::NotReporter)]
    pub reporter: Signer<'info>,
    #[account(seeds = [CONFIG_SEED], bump = config.bump)]
    pub config: Account<'info, Config>,
    #[account(seeds = [ASSET_SEED, asset_id.to_le_bytes().as_ref()], bump = asset.bump)]
    pub asset: Account<'info, Asset>,
    #[account(init, payer = reporter, space = 8 + Report::INIT_SPACE, seeds = [REPORT_SEED, asset_id.to_le_bytes().as_ref(), period.to_le_bytes().as_ref()], bump)]
    pub report: Account<'info, Report>,
    pub system_program: Program<'info, System>,
}

pub fn handle_submit_report(ctx: Context<SubmitReport>, asset_id: u32, period: u32, hash: [u8; 32]) -> Result<()> {
    let r = &mut ctx.accounts.report;
    r.asset_id = asset_id;
    r.period = period;
    r.hash = hash;
    r.submitted_at = Clock::get()?.unix_timestamp;
    r.bump = ctx.bumps.report;
    emit!(ReportSubmitted { asset_id, period, hash });
    Ok(())
}

#[derive(Accounts)]
#[instruction(asset_id: u32, period: u32)]
pub struct DepositDistribution<'info> {
    #[account(mut, address = config.issuer @ ErrorCode::NotIssuer)]
    pub issuer: Signer<'info>,
    #[account(mut, seeds = [CONFIG_SEED], bump = config.bump)]
    pub config: Account<'info, Config>,
    #[account(seeds = [ASSET_SEED, asset_id.to_le_bytes().as_ref()], bump = asset.bump)]
    pub asset: Account<'info, Asset>,
    #[account(seeds = [REPORT_SEED, asset_id.to_le_bytes().as_ref(), period.to_le_bytes().as_ref()], bump = report.bump)]
    pub report: Option<Account<'info, Report>>,
    #[account(init, payer = issuer, space = 8 + DistributionRecord::INIT_SPACE, seeds = [DISTRIBUTION_SEED, asset_id.to_le_bytes().as_ref(), period.to_le_bytes().as_ref()], bump)]
    pub record: Account<'info, DistributionRecord>,
    #[account(address = config.usdc_mint @ ErrorCode::ConfigMismatch)]
    pub usdc_mint: Account<'info, Mint>,
    #[account(mut, token::mint = usdc_mint, token::authority = issuer)]
    pub issuer_usdc: Account<'info, TokenAccount>,
    #[account(mut, seeds = [DIST_VAULT_SEED], bump)]
    pub dist_vault: Account<'info, TokenAccount>,
    pub token_program: Program<'info, Token>,
    pub system_program: Program<'info, System>,
}

pub fn handle_deposit_distribution(ctx: Context<DepositDistribution>, asset_id: u32, period: u32, amount: u64) -> Result<()> {
    require!(amount > 0, ErrorCode::BadAmount);
    require!(ctx.accounts.config.issued_units > 0, ErrorCode::NoUnits);
    let report_hash = ctx.accounts.report.as_ref().map(|r| r.hash);
    if ctx.accounts.asset.kind == AssetKind::PerformanceLinked {
        require!(report_hash.is_some(), ErrorCode::ReportRequired);
    }
    token::transfer_checked(
        CpiContext::new(
            ctx.accounts.token_program.key(),
            TransferChecked {
                from: ctx.accounts.issuer_usdc.to_account_info(),
                mint: ctx.accounts.usdc_mint.to_account_info(),
                to: ctx.accounts.dist_vault.to_account_info(),
                authority: ctx.accounts.issuer.to_account_info(),
            },
        ),
        amount,
        ctx.accounts.usdc_mint.decimals,
    )?;
    let rec = &mut ctx.accounts.record;
    rec.asset_id = asset_id;
    rec.period = period;
    rec.amount = amount;
    rec.reported = report_hash.is_some();
    rec.bump = ctx.bumps.record;
    let cfg = &mut ctx.accounts.config;
    let add = (amount as u128).checked_mul(ACC_SCALE).ok_or(error!(ErrorCode::Overflow))? / (cfg.issued_units as u128);
    cfg.acc_per_unit = cfg.acc_per_unit.checked_add(add).ok_or(error!(ErrorCode::Overflow))?;
    emit!(Distributed {
        asset_id,
        period,
        amount_usdc: amount,
        reported: report_hash.is_some(),
        report_hash: report_hash.unwrap_or([0u8; 32]),
        acc_per_unit: cfg.acc_per_unit,
    });
    Ok(())
}

#[derive(Accounts)]
pub struct ClaimDistribution<'info> {
    pub owner: Signer<'info>,
    #[account(seeds = [CONFIG_SEED], bump = config.bump)]
    pub config: Account<'info, Config>,
    #[account(mut, seeds = [INVESTOR_SEED, owner.key().as_ref()], bump = investor.bump)]
    pub investor: Account<'info, Investor>,
    #[account(address = config.usdc_mint @ ErrorCode::ConfigMismatch)]
    pub usdc_mint: Account<'info, Mint>,
    #[account(mut, token::mint = usdc_mint, token::authority = owner)]
    pub owner_usdc: Account<'info, TokenAccount>,
    #[account(mut, seeds = [DIST_VAULT_SEED], bump)]
    pub dist_vault: Account<'info, TokenAccount>,
    pub token_program: Program<'info, Token>,
}

pub fn handle_claim_distribution(ctx: Context<ClaimDistribution>) -> Result<()> {
    let acc = ctx.accounts.config.acc_per_unit;
    let inv = &mut ctx.accounts.investor;
    checkpoint(inv, acc)?;
    let owed = inv.pending;
    require!(owed > 0, ErrorCode::NothingToClaim);
    inv.pending = 0;
    inv.claimed = inv.claimed.saturating_add(owed);
    {
        let a = &ctx.accounts;
        vault_transfer(&a.token_program, &a.dist_vault, &a.usdc_mint, a.owner_usdc.to_account_info(), &a.config, owed)?;
    }
    emit!(DistributionClaimed { owner: ctx.accounts.owner.key(), amount_usdc: owed });
    Ok(())
}

#[derive(Accounts)]
pub struct WithdrawProceeds<'info> {
    #[account(address = config.issuer @ ErrorCode::NotIssuer)]
    pub issuer: Signer<'info>,
    #[account(mut, seeds = [CONFIG_SEED], bump = config.bump)]
    pub config: Account<'info, Config>,
    #[account(address = config.usdc_mint @ ErrorCode::ConfigMismatch)]
    pub usdc_mint: Account<'info, Mint>,
    #[account(mut, seeds = [USDC_VAULT_SEED], bump)]
    pub usdc_vault: Account<'info, TokenAccount>,
    #[account(mut, token::mint = usdc_mint)]
    pub to: Account<'info, TokenAccount>,
    pub token_program: Program<'info, Token>,
}

pub fn handle_withdraw_proceeds(ctx: Context<WithdrawProceeds>, amount: u64) -> Result<()> {
    require!(amount <= ctx.accounts.config.proceeds_available, ErrorCode::ExceedsProceeds);
    {
        let a = &ctx.accounts;
        vault_transfer(&a.token_program, &a.usdc_vault, &a.usdc_mint, a.to.to_account_info(), &a.config, amount)?;
    }
    ctx.accounts.config.proceeds_available -= amount;
    Ok(())
}
