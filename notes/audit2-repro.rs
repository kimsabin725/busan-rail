//! Second independent audit: exploit attempts against the fixed code + randomized invariants.
#![allow(dead_code, clippy::too_many_arguments)]

include!("common/harness.rs");

use anchor_lang::solana_program::instruction::AccountMeta;

fn vault(e: &Env) -> u64 {
    e.token_amount(&pda(&[USDC_VAULT_SEED], &e.pid))
}
fn dvault(e: &Env) -> u64 {
    e.token_amount(&pda(&[DIST_VAULT_SEED], &e.pid))
}
fn short(r: &Result<(), String>) -> String {
    match r {
        Ok(()) => "OK".into(),
        Err(s) => {
            let l: Vec<&str> = s.lines().filter(|l| l.contains("Error") || l.contains("failed") || l.contains("panicked")).collect();
            format!("ERR {} | {}", s.lines().next().unwrap_or(""), l.join(" | "))
        }
    }
}

impl Env {
    fn sub(&self, round: u32, w: &Pubkey) -> Option<Subscription> {
        self.svm.get_account(&self.sub_pda(round, w)).filter(|a| !a.data.is_empty()).map(|a| Subscription::try_deserialize(&mut a.data.as_slice()).unwrap())
    }
    fn supply(&self) -> u64 {
        u64::from_le_bytes(self.svm.get_account(&self.shares).unwrap().data[36..44].try_into().unwrap())
    }
    fn subscribe_ix(&self, k: &Pubkey, round: u32, amount: u64) -> Instruction {
        Instruction::new_with_bytes(
            self.pid,
            &rail::instruction::Subscribe { amount }.data(),
            rail::accounts::Subscribe {
                owner: *k,
                config: self.config,
                investor: self.investor_pda(k),
                offering: self.offering_pda(round),
                subscription: self.sub_pda(round, k),
                usdc_mint: self.usdc,
                owner_usdc: ata(k, &self.usdc, &spl::ID),
                usdc_vault: pda(&[USDC_VAULT_SEED], &self.pid),
                token_program: spl::ID,
                system_program: system_program::ID,
            }
            .to_account_metas(None),
        )
    }
    fn close_ix(&self, caller: &Pubkey, round: u32) -> Instruction {
        Instruction::new_with_bytes(
            self.pid,
            &rail::instruction::CloseOffering {}.data(),
            rail::accounts::CloseOffering { caller: *caller, config: self.config, offering: self.offering_pda(round) }.to_account_metas(None),
        )
    }
    fn refund_ix(&self, caller: &Pubkey, round: u32, owner: &Pubkey) -> Instruction {
        Instruction::new_with_bytes(
            self.pid,
            &rail::instruction::Refund {}.data(),
            rail::accounts::Refund {
                caller: *caller,
                config: self.config,
                offering: self.offering_pda(round),
                subscription: self.sub_pda(round, owner),
                usdc_mint: self.usdc,
                owner_usdc: ata(owner, &self.usdc, &spl::ID),
                usdc_vault: pda(&[USDC_VAULT_SEED], &self.pid),
                token_program: spl::ID,
            }
            .to_account_metas(None),
        )
    }
    fn withdraw_to(&mut self, to: Pubkey, amount: u64) -> Result<(), String> {
        let issuer = self.issuer.insecure_clone();
        let ix = Instruction::new_with_bytes(
            self.pid,
            &rail::instruction::WithdrawProceeds { amount }.data(),
            rail::accounts::WithdrawProceeds { issuer: issuer.pubkey(), config: self.config, usdc_mint: self.usdc, usdc_vault: pda(&[USDC_VAULT_SEED], &self.pid), to, token_program: spl::ID }.to_account_metas(None),
        );
        self.send(&[ix], &[&issuer])
    }
    fn distribute_with(&mut self, asset_id: u32, period: u32, amount: u64, report: Option<Pubkey>) -> Result<(), String> {
        let issuer = self.issuer.insecure_clone();
        let src = self.fund_usdc(&issuer.pubkey(), amount);
        let ix = Instruction::new_with_bytes(
            self.pid,
            &rail::instruction::DepositDistribution { asset_id, period, amount }.data(),
            rail::accounts::DepositDistribution {
                issuer: issuer.pubkey(),
                config: self.config,
                asset: pda(&[ASSET_SEED, &asset_id.to_le_bytes()], &self.pid),
                report,
                usdc_mint: self.usdc,
                issuer_usdc: src,
                record: pda(&[DISTRIBUTION_SEED, &asset_id.to_le_bytes(), &period.to_le_bytes()], &self.pid),
                dist_vault: pda(&[DIST_VAULT_SEED], &self.pid),
                token_program: spl::ID,
                system_program: system_program::ID,
            }
            .to_account_metas(None),
        );
        self.send(&[ix], &[&issuer])
    }
    fn record(&self, asset_id: u32, period: u32) -> DistributionRecord {
        let p = pda(&[DISTRIBUTION_SEED, &asset_id.to_le_bytes(), &period.to_le_bytes()], &self.pid);
        DistributionRecord::try_deserialize(&mut self.svm.get_account(&p).unwrap().data.as_slice()).unwrap()
    }
}

/// Env without initialize.
fn boot() -> Env {
    let pid = rail::id();
    let mut svm = LiteSVM::new();
    svm.add_program(pid, include_bytes!(concat!(env!("CARGO_TARGET_TMPDIR"), "/../deploy/rail.so"))).unwrap();
    let issuer = Env::funded(&mut svm);
    let verifier = Env::funded(&mut svm);
    let custodian = Env::funded(&mut svm);
    let reporter = Env::funded(&mut svm);
    let pd = programdata(&pid);
    let mut acct = svm.get_account(&pd).unwrap();
    acct.data[12] = 1;
    acct.data[13..45].copy_from_slice(issuer.pubkey().as_ref());
    svm.set_account(pd, acct).unwrap();
    let mut e = Env { svm, pid, issuer, verifier, custodian, reporter, usdc: Pubkey::default(), config: pda(&[CONFIG_SEED], &pid), shares: pda(&[SHARE_MINT_SEED], &pid) };
    e.usdc = e.classic_mint(6);
    e
}

// ============================ 1. first-audit findings, re-attacked ============================ //

/// A1-high: every way a successful-round subscriber can be denied units; is the money ever the issuer's?
#[test]
fn v1_high_unissued_money_never_reaches_issuer() {
    let mut e = Env::new();
    let a = e.investor(600 * PRICE, SG);
    let b = e.investor(600 * PRICE, HK);
    let c = e.investor(600 * PRICE, SG);
    let d = e.investor(600 * PRICE, HK);
    e.funded_round(&[(&a, 100)]);
    e.withdraw_proceeds(100 * PRICE).unwrap();
    let round = e.open_offering(1000 * PRICE, 24).unwrap();
    for k in [&a, &b, &c, &d] {
        e.subscribe(k, round, 250 * PRICE).unwrap();
    }
    let s = Env::funded(&mut e.svm);
    e.close_offering(&s, round).unwrap();
    // custodian sets cap == issued (allowed), issuer tries everything
    e.attest(100).unwrap();
    for k in [&a, &b, &c, &d] {
        expect_err(e.claim_units(k, round), "CapExceeded");
    }
    expect_err(e.withdraw_proceeds(1), "ExceedsProceeds");
    // cap for exactly one more subscriber; b claims; verifier revokes c; d hits max_holders later
    e.attest(350).unwrap();
    e.claim_units(&b, round).unwrap();
    e.revoke(&c.pubkey());
    expect_err(e.claim_units(&c, round), "NotEligible");
    expect_err(e.withdraw_proceeds(250 * PRICE + 1), "ExceedsProceeds");
    e.withdraw_proceeds(250 * PRICE).unwrap();
    assert_eq!(vault(&e), 750 * PRICE, "three unsettled subscriptions fully backed");
    // all three leave on their own (revoked c included)
    for k in [&a, &c, &d] {
        e.refund(k, round, &k.pubkey(), None).unwrap();
        assert_eq!(e.usdc_of(&k.pubkey()), 600 * PRICE - if k.pubkey() == a.pubkey() { 100 * PRICE } else { 0 });
    }
    assert_eq!(vault(&e), 0);
    assert_eq!(e.config().proceeds_available, 0);
}

/// A1-medium (self-fill): RESIDUAL. A shill fills the shortfall, closes, and leaves in ONE transaction;
/// the round is "Succeeded" with raised == target although only 20% was real money.
#[test]
fn v2_selffill_flash_success_residual() {
    let mut e = Env::new();
    let real = e.investor(100 * PRICE, SG);
    let shill = e.investor(400 * PRICE, HK);
    let round = e.open_offering(500 * PRICE, 24).unwrap();
    e.subscribe(&real, round, 100 * PRICE).unwrap();
    let ixs = [e.subscribe_ix(&shill.pubkey(), round, 400 * PRICE), e.close_ix(&shill.pubkey(), round), e.refund_ix(&shill.pubkey(), round, &shill.pubkey())];
    e.send(&ixs, &[&shill]).unwrap();
    assert_eq!(e.usdc_of(&shill.pubkey()), 400 * PRICE, "shill is whole again in the same transaction");
    let o = e.offering(round);
    assert_eq!((o.status, o.raised, o.target), (OfferingStatus::Succeeded, 500 * PRICE, 500 * PRICE));
    assert_eq!(vault(&e), 100 * PRICE, "but only 100 is actually there");
    // The real investor, seeing Succeeded/raised==target, claims; the issuer is paid.
    e.attest(100).unwrap();
    e.claim_units(&real, round).unwrap();
    e.withdraw_proceeds(100 * PRICE).unwrap();
    assert_eq!(e.usdc_of(&e.issuer.pubkey()), 100 * PRICE);
    // (The investor had to sign claim_units and could have refunded instead: hence residual, not high.)
}

/// A1-medium (holder-slot griefing): the receiver's signature is checked ON-CHAIN, not only by the client.
#[test]
fn v3_receiver_signature_enforced_on_chain() {
    let mut e = Env::new();
    let a = e.investor(100 * PRICE, SG);
    let w = e.investor(0, SG);
    e.funded_round(&[(&a, 100)]);
    let mut ix = e.transfer_ix(&a.pubkey(), &w.pubkey(), 1);
    for m in ix.accounts.iter_mut() {
        if m.pubkey == w.pubkey() {
            *m = AccountMeta::new_readonly(w.pubkey(), false);
        }
    }
    expect_err(e.send(&[ix], &[&a]), "AccountNotSigner");
    // to_owner signs but to_investor / to_shares belong to someone else
    let x = e.investor(0, HK);
    let mut ix = e.transfer_ix(&a.pubkey(), &w.pubkey(), 1);
    let (winv, xinv) = (e.investor_pda(&w.pubkey()), e.investor_pda(&x.pubkey()));
    for m in ix.accounts.iter_mut() {
        if m.pubkey == winv {
            m.pubkey = xinv;
        }
    }
    expect_err(e.send(&[ix], &[&a, &w]), "ConstraintSeeds");
    let mut ix = e.transfer_ix(&a.pubkey(), &w.pubkey(), 1);
    let (wsh, xsh) = (ata(&w.pubkey(), &e.shares, &t22::ID), ata(&x.pubkey(), &e.shares, &t22::ID));
    for m in ix.accounts.iter_mut() {
        if m.pubkey == wsh {
            m.pubkey = xsh;
        }
    }
    let r = e.send(&[ix], &[&a, &w]);
    println!("to_shares substitution: {}", short(&r));
    assert!(r.is_err());
    // from side: owner signs but passes another holder's investor/shares
    let mut ix = e.transfer_ix(&w.pubkey(), &x.pubkey(), 1);
    let (ainv, ash) = (e.investor_pda(&a.pubkey()), ata(&a.pubkey(), &e.shares, &t22::ID));
    for m in ix.accounts.iter_mut() {
        if m.pubkey == winv {
            m.pubkey = ainv;
        }
        if m.pubkey == wsh {
            m.pubkey = ash;
        }
    }
    expect_err(e.send(&[ix], &[&w, &x]), "ConstraintSeeds");
    assert_eq!(e.config().holder_count, 1);
    assert_eq!(e.inv(&a.pubkey()).units, 100);
}

/// A1-medium (deadline): boundary and overflow.
#[test]
fn v4_deadline_bounds() {
    let mut e = Env::new();
    let open = |e: &mut Env, deadline: i64| {
        let issuer = e.issuer.insecure_clone();
        let round = e.config().current_round + 1;
        let ix = Instruction::new_with_bytes(
            e.pid,
            &rail::instruction::OpenOffering { target: PRICE, deadline }.data(),
            rail::accounts::OpenOffering { issuer: issuer.pubkey(), config: e.config, offering: e.offering_pda(round), system_program: system_program::ID }.to_account_metas(None),
        );
        e.send(&[ix], &[&issuer])
    };
    let now = e.now();
    expect_err(open(&mut e, now + MAX_OFFERING_SECS + 1), "DeadlineTooFar");
    expect_err(open(&mut e, i64::MAX), "DeadlineTooFar");
    expect_err(open(&mut e, now), "BadDeadline");
    expect_err(open(&mut e, i64::MIN), "BadDeadline");
    open(&mut e, now + MAX_OFFERING_SECS).unwrap();
    // clock near i64::MAX: `now + MAX_OFFERING_SECS` overflows -> must fail, not wrap
    let mut e = Env::new();
    let mut c = e.svm.get_sysvar::<Clock>();
    c.unix_timestamp = i64::MAX - 10;
    e.svm.set_sysvar(&c);
    let r = open(&mut e, i64::MAX);
    println!("open near i64::MAX: {}", short(&r));
    assert!(r.is_err());
}

/// A1-medium (reports / repeated distributions).
#[test]
fn v5_distribution_record_and_reports() {
    let mut e = Env::new();
    let a = e.investor(100 * PRICE, SG);
    e.funded_round(&[(&a, 100)]);
    let lease = e.add_asset("lease", AssetKind::FixedIncome);
    let solar = e.add_asset("solar", AssetKind::PerformanceLinked);
    let solar2 = e.add_asset("solar2", AssetKind::PerformanceLinked);
    let reporter = e.reporter.insecure_clone();
    // pre-funding the record PDA does not block the distribution
    let rec = pda(&[DISTRIBUTION_SEED, &lease.to_le_bytes(), &1u32.to_le_bytes()], &e.pid);
    e.svm.airdrop(&rec, 5_000_000).unwrap();
    e.distribute(lease, 1, 100 * USDC).unwrap();
    let r = e.distribute(lease, 1, 100 * USDC);
    println!("second distribution same (asset, period): {}", short(&r));
    expect_err(r, "already in use");
    // a record for (lease,1) neither blocks nor satisfies (solar,1)
    expect_err(e.distribute(solar, 1, 100 * USDC), "ReportRequired");
    e.submit_report_as(&reporter, solar, 1, [1u8; 32]).unwrap();
    // report of (solar,1) offered for (solar2,1) and for (solar,2)
    let rp = e.report_pda(solar, 1);
    expect_err(e.distribute_with(solar2, 1, 100 * USDC, Some(rp)), "ConstraintSeeds");
    expect_err(e.distribute_with(solar, 2, 100 * USDC, Some(rp)), "ConstraintSeeds");
    expect_err(e.distribute_with(solar, 1, 100 * USDC, None), "ReportRequired");
    // garbage account as report
    let r = e.distribute_with(solar, 2, 100 * USDC, Some(e.config));
    println!("config as report: {}", short(&r));
    assert!(r.is_err());
    e.distribute(solar, 1, 100 * USDC).unwrap();
    assert!(e.distribute(solar, 1, 100 * USDC).is_err());
    assert!(e.record(solar, 1).reported);
    // INFO: fixed-income with an existing report can be recorded as "unreported" by omitting it
    e.submit_report_as(&reporter, lease, 2, [2u8; 32]).unwrap();
    e.distribute_with(lease, 2, 100 * USDC, None).unwrap();
    assert!(!e.record(lease, 2).reported, "issuer chose to hide an existing report");
    // ACCEPTED LIMITATION: re-label. A fresh FixedIncome asset pays performance money with no report.
    let relabel = e.add_asset("solar (as lease)", AssetKind::FixedIncome);
    e.distribute(relabel, 1, 100 * USDC).unwrap();
    // ... and unlimited periods on the same fixed-income asset
    for p in 100..105 {
        e.distribute(lease, p, USDC).unwrap();
    }
}

/// A1-low: role distinctness (all six pairs), jurisdiction 0, self transfer.
#[test]
fn v6_roles_jurisdiction_selftransfer() {
    for (i, j) in [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)] {
        let mut e = boot();
        let keys = [e.issuer.insecure_clone(), e.verifier.insecure_clone(), e.custodian.insecure_clone(), e.reporter.insecure_clone()];
        let dup = keys[i].insecure_clone();
        match j {
            1 => e.verifier = dup,
            2 => e.custodian = dup,
            _ => e.reporter = dup,
        }
        let issuer = e.issuer.insecure_clone();
        expect_err(e.initialize_as(&issuer), "RolesMustDiffer");
    }
    let mut e = boot();
    let issuer = e.issuer.insecure_clone();
    e.initialize_as(&issuer).unwrap();
    let w = e.wallet(0);
    expect_err(e.approve(&w.pubkey(), 0), "BadJurisdiction");
    // re-approval with a blocked code after a valid approval must not flip state
    e.approve(&w.pubkey(), SG).unwrap();
    expect_err(e.approve(&w.pubkey(), KR), "BlockedJurisdiction");
    assert_eq!(e.inv(&w.pubkey()).jurisdiction, SG);
    // self transfer
    let a = e.investor(10 * PRICE, SG);
    e.funded_round(&[(&a, 10)]);
    let r = e.transfer_units(&a, &a, 1);
    println!("self transfer: {}", short(&r));
    assert!(r.is_err());
    assert_eq!((e.inv(&a.pubkey()).units, e.config().holder_count), (10, 1));
}

// ============================ 2. new attack surface ============================================ //

/// Double-spend matrix on a subscription.
#[test]
fn n1_claim_refund_matrix() {
    let mut e = Env::new();
    let a = e.investor(100 * PRICE, SG);
    let b = e.investor(100 * PRICE, HK);
    let c = e.investor(100 * PRICE, SG);
    let s = Env::funded(&mut e.svm);
    let round = e.open_offering(300 * PRICE, 24).unwrap();
    for k in [&a, &b, &c] {
        e.subscribe(k, round, 100 * PRICE).unwrap();
    }
    // refund while Open: not even the subscriber
    expect_err(e.refund(&a, round, &a.pubkey(), None), "OfferingNotFailed");
    e.close_offering(&s, round).unwrap();
    let closed_at = e.offering(round).closed_at;
    assert_eq!(closed_at, e.now());
    e.attest(300).unwrap();
    // a: claim, then refund (self, stranger, after grace) -> never
    e.claim_units(&a, round).unwrap();
    expect_err(e.refund(&a, round, &a.pubkey(), None), "AlreadySettled");
    // claim+refund in one transaction
    let cl = Instruction::new_with_bytes(
        e.pid,
        &rail::instruction::ClaimUnits {}.data(),
        rail::accounts::ClaimUnits {
            owner: c.pubkey(),
            config: e.config,
            investor: e.investor_pda(&c.pubkey()),
            offering: e.offering_pda(round),
            subscription: e.sub_pda(round, &c.pubkey()),
            share_mint: e.shares,
            owner_shares: ata(&c.pubkey(), &e.shares, &t22::ID),
            token_2022_program: t22::ID,
        }
        .to_account_metas(None),
    );
    let rf = e.refund_ix(&c.pubkey(), round, &c.pubkey());
    expect_err(e.send(&[cl.clone(), rf.clone()], &[&c]), "AlreadySettled");
    expect_err(e.send(&[rf.clone(), cl.clone()], &[&c]), "AlreadySettled");
    expect_err(e.send(&[rf.clone(), rf.clone()], &[&c]), "AlreadySettled");
    assert_eq!(e.sub(round, &c.pubkey()).unwrap().settled, false);
    // b: refund, then claim -> no free units; refund twice -> no
    e.refund(&b, round, &b.pubkey(), None).unwrap();
    expect_err(e.claim_units(&b, round), "AlreadySettled");
    expect_err(e.refund(&b, round, &b.pubkey(), None), "AlreadySettled");
    // b's refund cannot be paid to the wrong subscription/round pairing
    // grace boundary for strangers on c
    let now = e.now();
    e.warp_secs(closed_at + REFUND_GRACE_SECS - now); // exactly closed_at + grace
    assert_eq!(e.now(), closed_at + REFUND_GRACE_SECS);
    expect_err(e.refund(&s, round, &c.pubkey(), None), "RefundNotAllowed");
    e.warp_secs(1);
    expect_err(e.refund(&s, round, &a.pubkey(), None), "AlreadySettled");
    e.refund(&s, round, &c.pubkey(), None).unwrap();
    expect_err(e.claim_units(&c, round), "AlreadySettled");
    let cfg = e.config();
    assert_eq!((cfg.issued_units, cfg.proceeds_available, vault(&e)), (100, 100 * PRICE, 100 * PRICE));
    assert_eq!(e.offering(round).raised, 300 * PRICE, "INFO: raised still says 300 after 200 went home");
    e.withdraw_proceeds(100 * PRICE).unwrap();
    assert_eq!(vault(&e), 0);
}

/// Subscription of round X cannot be settled against offering Y.
#[test]
fn n2_cross_round_substitution() {
    let mut e = Env::new();
    let a = e.investor(200 * PRICE, SG);
    let s = Env::funded(&mut e.svm);
    // round 1 fails with a's 100; round 2 succeeds with a's 100
    let r1 = e.open_offering(500 * PRICE, 1).unwrap();
    e.subscribe(&a, r1, 100 * PRICE).unwrap();
    e.warp_secs(2 * 3600);
    e.close_offering(&s, r1).unwrap();
    let r2 = e.open_offering(100 * PRICE, 1).unwrap();
    e.subscribe(&a, r2, 100 * PRICE).unwrap();
    e.close_offering(&s, r2).unwrap();
    e.attest(1000).unwrap();
    // claim round-1 (failed) subscription through the round-2 (succeeded) offering
    let cl = |e: &Env, off: u32, sub: u32| {
        Instruction::new_with_bytes(
            e.pid,
            &rail::instruction::ClaimUnits {}.data(),
            rail::accounts::ClaimUnits {
                owner: a.pubkey(),
                config: e.config,
                investor: e.investor_pda(&a.pubkey()),
                offering: e.offering_pda(off),
                subscription: e.sub_pda(sub, &a.pubkey()),
                share_mint: e.shares,
                owner_shares: ata(&a.pubkey(), &e.shares, &t22::ID),
                token_2022_program: t22::ID,
            }
            .to_account_metas(None),
        )
    };
    let ix = cl(&e, r2, r1);
    expect_err(e.send(&[ix], &[&a]), "ConstraintSeeds");
    // stranger refunds the round-2 (succeeded, within grace) subscription through the failed offering
    let mut ix = e.refund_ix(&s.pubkey(), r1, &a.pubkey());
    let (s1, s2) = (e.sub_pda(r1, &a.pubkey()), e.sub_pda(r2, &a.pubkey()));
    for m in ix.accounts.iter_mut() {
        if m.pubkey == s1 {
            m.pubkey = s2;
        }
    }
    expect_err(e.send(&[ix], &[&s]), "ConstraintSeeds");
    let ix = cl(&e, r2, r2);
    e.send(&[ix], &[&a]).unwrap();
    e.withdraw_proceeds(100 * PRICE).unwrap();
    expect_err(e.withdraw_proceeds(1), "ExceedsProceeds");
    assert_eq!(vault(&e), 100 * PRICE, "failed-round money untouched by a full withdrawal");
    e.refund(&s, r1, &a.pubkey(), None).unwrap();
    assert_eq!(vault(&e), 0);
}

/// NEW (medium, liveness): after the 14-day grace anyone can empty a successful round. The custodian's
/// attestation follows the purchase of onshore units, which the issuer cannot fund from the locked
/// subscriptions, so a late attestation is the normal case, not the exception.
#[test]
fn n3_stranger_voids_a_successful_round_after_grace() {
    let mut e = Env::new();
    let a = e.investor(300 * PRICE, SG);
    let b = e.investor(200 * PRICE, HK);
    let griefer = Env::funded(&mut e.svm);
    let round = e.open_offering(500 * PRICE, 24).unwrap();
    e.subscribe(&a, round, 300 * PRICE).unwrap();
    e.subscribe(&b, round, 200 * PRICE).unwrap();
    e.close_offering(&griefer, round).unwrap(); // early close: the clock starts now
    // issuer has no access to the 500 to buy onshore units; custodian has nothing to attest yet
    expect_err(e.withdraw_proceeds(1), "ExceedsProceeds");
    e.warp_secs(REFUND_GRACE_SECS + 1);
    e.refund(&griefer, round, &a.pubkey(), None).unwrap();
    e.refund(&griefer, round, &b.pubkey(), None).unwrap();
    // the attestation arrives on day 15: nobody is left
    e.attest(500).unwrap();
    expect_err(e.claim_units(&a, round), "AlreadySettled");
    expect_err(e.claim_units(&b, round), "AlreadySettled");
    expect_err(e.subscribe(&a, round, 300 * PRICE), "OfferingNotOpen");
    assert_eq!((vault(&e), e.config().proceeds_available, e.config().issued_units), (0, 0, 0));
    assert_eq!(e.offering(round).status, OfferingStatus::Succeeded);
}

/// NEW (low): subscriptions are non-binding. Admitted wallets fill a round, shut real demand out
/// (no oversubscription), close it early and leave at no cost.
#[test]
fn n4_squatters_consume_a_round_for_free() {
    let mut e = Env::new();
    let sq1 = e.investor(600 * PRICE, SG);
    let sq2 = e.investor(400 * PRICE, HK);
    let real = e.investor(300 * PRICE, SG);
    let round = e.open_offering(1000 * PRICE, 24).unwrap();
    e.subscribe(&sq1, round, 600 * PRICE).unwrap();
    e.subscribe(&sq2, round, 400 * PRICE).unwrap();
    expect_err(e.subscribe(&real, round, PRICE), "Oversubscribed");
    e.close_offering(&sq1, round).unwrap();
    e.refund(&sq1, round, &sq1.pubkey(), None).unwrap();
    e.refund(&sq2, round, &sq2.pubkey(), None).unwrap();
    expect_err(e.subscribe(&real, round, PRICE), "OfferingNotOpen");
    assert_eq!((e.usdc_of(&sq1.pubkey()), e.usdc_of(&sq2.pubkey()), vault(&e)), (600 * PRICE, 400 * PRICE, 0));
    assert_eq!(e.offering(round).status, OfferingStatus::Succeeded);
}

/// Per-holder pre-check bypasses: is the money always recoverable, is the limit ever exceeded?
#[test]
fn n5_holder_limit_bypass_attempts() {
    let mut e = Env::new();
    let a = e.investor(1200 * PRICE, SG);
    let b = e.investor(600 * PRICE, HK);
    let s = Env::funded(&mut e.svm);
    e.funded_round(&[(&b, 100)]);
    // (1) subscribe 600, then receive 100 by transfer before claiming
    let r2 = e.open_offering(600 * PRICE, 24).unwrap();
    e.subscribe(&a, r2, 600 * PRICE).unwrap();
    e.close_offering(&s, r2).unwrap();
    e.transfer_units(&b, &a, 100).unwrap();
    e.attest(5000).unwrap();
    expect_err(e.claim_units(&a, r2), "HolderLimitExceeded");
    // (2) pre-check ignores unsettled subscriptions of earlier successful rounds
    let r3 = e.open_offering(500 * PRICE, 24).unwrap();
    e.subscribe(&a, r3, 500 * PRICE).unwrap(); // 100 held + 600 pending (r2) + 500 pending (r3)
    e.close_offering(&s, r3).unwrap();
    e.claim_units(&a, r3).unwrap(); // 600 held
    expect_err(e.claim_units(&a, r2), "HolderLimitExceeded");
    assert_eq!(e.inv(&a.pubkey()).units, 600);
    // move units out, claim again -> still bounded at each moment
    e.transfer_units(&a, &b, 600).unwrap();
    e.claim_units(&a, r2).unwrap();
    assert_eq!((e.inv(&a.pubkey()).units, e.inv(&b.pubkey()).units), (600, 600));
    expect_err(e.transfer_units(&a, &b, 1), "HolderLimitExceeded");
    let cfg = e.config();
    assert_eq!((cfg.issued_units, cfg.holder_count, cfg.proceeds_available), (1200, 2, 1200 * PRICE));
    assert_eq!(vault(&e), 1200 * PRICE);
    // (3) max_holders is not pre-checked at subscribe: the 4th wallet pays, cannot claim, gets out
    let c = e.investor(10 * PRICE, SG);
    let d = e.investor(10 * PRICE, SG);
    let r4 = e.open_offering(20 * PRICE, 24).unwrap();
    e.subscribe(&c, r4, 10 * PRICE).unwrap();
    e.subscribe(&d, r4, 10 * PRICE).unwrap();
    e.close_offering(&s, r4).unwrap();
    e.claim_units(&c, r4).unwrap();
    expect_err(e.claim_units(&d, r4), "TooManyHolders");
    e.refund(&d, r4, &d.pubkey(), None).unwrap();
    assert_eq!(e.usdc_of(&d.pubkey()), 10 * PRICE);
}

/// Oversubscription ordering: the token transfer happens before the check; is anything left behind?
#[test]
fn n6_oversubscription_reverts_cleanly() {
    let mut e = Env::new();
    let a = e.investor(600 * PRICE, SG);
    let round = e.open_offering(100 * PRICE, 24).unwrap();
    expect_err(e.subscribe(&a, round, 101 * PRICE), "Oversubscribed");
    assert_eq!((vault(&e), e.usdc_of(&a.pubkey()), e.offering(round).raised), (0, 600 * PRICE, 0));
    assert!(e.sub(round, &a.pubkey()).is_none());
    e.subscribe(&a, round, 100 * PRICE).unwrap();
    expect_err(e.subscribe(&a, round, PRICE), "Oversubscribed");
    // deadline boundary: subscribe at exactly `deadline` is allowed, close is not (unless reached)
    let b = e.investor(600 * PRICE, SG);
    let s = Env::funded(&mut e.svm);
    e.close_offering(&s, round).unwrap();
    let r2 = e.open_offering(200 * PRICE, 1).unwrap();
    e.warp_secs(3600);
    assert_eq!(e.now(), e.offering(r2).deadline);
    e.subscribe(&b, r2, 100 * PRICE).unwrap();
    expect_err(e.close_offering(&s, r2), "OfferingStillRunning");
    e.warp_secs(1);
    expect_err(e.subscribe(&b, r2, 100 * PRICE), "OfferingExpired");
    e.close_offering(&s, r2).unwrap();
    assert_eq!(e.offering(r2).status, OfferingStatus::Failed);
    // closing twice / closing an old round does not reopen or flip anything
    expect_err(e.close_offering(&s, r2), "OfferingNotOpen");
    let r3 = e.open_offering(200 * PRICE, 1).unwrap();
    expect_err(e.close_offering(&s, round), "OfferingNotOpen");
    assert!(e.config().round_open);
    let _ = r3;
}

/// INFO: where refunds and withdrawals may land.
#[test]
fn n7_destinations() {
    let mut e = Env::new();
    let a = e.investor(100 * PRICE, SG);
    let s = Env::funded(&mut e.svm);
    let round = e.open_offering(200 * PRICE, 1).unwrap();
    e.subscribe(&a, round, 100 * PRICE).unwrap();
    e.warp_secs(3601);
    e.close_offering(&s, round).unwrap();
    // a stranger creates a NON-ATA token account owned by the subscriber and refunds into it
    let aux = Keypair::new();
    let rent = e.svm.minimum_balance_for_rent_exemption(165);
    let ixs = [
        anchor_lang::solana_program::system_instruction::create_account(&s.pubkey(), &aux.pubkey(), rent, 165, &spl::ID),
        spl::instruction::initialize_account3(&spl::ID, &aux.pubkey(), &e.usdc, &a.pubkey()).unwrap(),
    ];
    e.send(&ixs, &[&s, &aux]).unwrap();
    e.refund(&s, round, &a.pubkey(), Some(aux.pubkey())).unwrap();
    assert_eq!((e.usdc_of(&a.pubkey()), e.token_amount(&aux.pubkey())), (0, 100 * PRICE));
    // refund into the vaults themselves is refused
    // issuer withdraws proceeds INTO the subscription vault: accounting drops, money stays -> stuck surplus
    let b = e.investor(100 * PRICE, SG);
    e.funded_round(&[(&b, 100)]);
    let v = pda(&[USDC_VAULT_SEED], &e.pid);
    let r = e.withdraw_to(v, 100 * PRICE);
    println!("withdraw_proceeds(to = usdc_vault): {}", short(&r));
    if r.is_ok() {
        assert_eq!((e.config().proceeds_available, vault(&e)), (0, 100 * PRICE));
        expect_err(e.withdraw_proceeds(1), "ExceedsProceeds");
    }
}

/// Custodian / verifier / issuer trying to trap or squeeze investors: is any USDC lost?
#[test]
fn n8_trap_attempts() {
    let mut e = Env::new();
    let a = e.investor(300 * PRICE, SG);
    let b = e.investor(300 * PRICE, HK);
    let s = Env::funded(&mut e.svm);
    let round = e.open_offering(600 * PRICE, 24).unwrap();
    e.subscribe(&a, round, 300 * PRICE).unwrap();
    e.subscribe(&b, round, 300 * PRICE).unwrap();
    e.close_offering(&s, round).unwrap();
    e.attest(300).unwrap();
    e.claim_units(&a, round).unwrap();
    // custodian pins the cap at issued; verifier revokes b; they wait out the grace
    e.attest(300).unwrap();
    expect_err(e.attest(299), "CapBelowIssued");
    e.revoke(&b.pubkey());
    e.warp_secs(REFUND_GRACE_SECS * 10);
    expect_err(e.withdraw_proceeds(300 * PRICE + 1), "ExceedsProceeds");
    e.withdraw_proceeds(300 * PRICE).unwrap();
    // b (revoked, no USDC ATA problems) still gets everything back, by anyone
    e.refund(&s, round, &b.pubkey(), None).unwrap();
    assert_eq!(e.usdc_of(&b.pubkey()), 300 * PRICE);
    assert_eq!(vault(&e), 0);
    // a revoked HOLDER: keeps units, keeps distributions, can sell to an admitted wallet, cannot be burned
    e.revoke(&a.pubkey());
    let lease = e.add_asset("lease", AssetKind::FixedIncome);
    e.distribute(lease, 1, 300 * USDC).unwrap();
    e.claim_distribution(&a).unwrap();
    let c = e.investor(0, SG);
    e.transfer_units(&a, &c, 300).unwrap();
    assert_eq!((e.inv(&a.pubkey()).units, e.inv(&c.pubkey()).units, e.config().holder_count), (0, 300, 1));
}

/// Raw Token-2022 operations on the frozen share account by its owner.
#[test]
fn n9_frozen_account_escape_attempts() {
    let mut e = Env::new();
    let a = e.investor(100 * PRICE, SG);
    let b = e.investor(0, SG);
    e.funded_round(&[(&a, 100)]);
    let (ash, bsh) = (ata(&a.pubkey(), &e.shares, &t22::ID), ata(&b.pubkey(), &e.shares, &t22::ID));
    let attempts: Vec<(&str, Instruction)> = vec![
        ("transfer", t22::instruction::transfer_checked(&t22::ID, &ash, &e.shares, &bsh, &a.pubkey(), &[], 1, 0).unwrap()),
        ("burn", t22::instruction::burn_checked(&t22::ID, &ash, &e.shares, &a.pubkey(), &[], 1, 0).unwrap()),
        ("approve", t22::instruction::approve_checked(&t22::ID, &ash, &e.shares, &b.pubkey(), &a.pubkey(), &[], 1, 0).unwrap()),
        ("close", t22::instruction::close_account(&t22::ID, &ash, &a.pubkey(), &a.pubkey(), &[]).unwrap()),
        ("thaw", t22::instruction::thaw_account(&t22::ID, &ash, &e.shares, &a.pubkey(), &[]).unwrap()),
        ("set_owner", t22::instruction::set_authority(&t22::ID, &ash, Some(&b.pubkey()), t22::instruction::AuthorityType::AccountOwner, &a.pubkey(), &[]).unwrap()),
    ];
    for (name, ix) in attempts {
        let r = e.send(&[ix], &[&a]);
        println!("raw {name}: {}", short(&r));
        assert!(r.is_err(), "{name} must fail");
    }
    // closing an EMPTY frozen account is possible; does it desync anything?
    let r = e.send(&[t22::instruction::close_account(&t22::ID, &bsh, &b.pubkey(), &b.pubkey(), &[]).unwrap()], &[&b]);
    println!("close empty frozen ATA: {}", short(&r));
    assert_eq!((e.shares_of(&a.pubkey()), e.supply(), e.config().issued_units), (100, 100, 100));
}

// ============================ 3. randomized multi-round invariants ============================= //

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545F4914F6CDD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

const START: u64 = 5_000 * PRICE;

fn fuzz(seed: u64, steps: usize) -> [u32; 14] {
    let mut rng = Rng(seed);
    let mut e = Env::new();
    let n = 6usize;
    let inv: Vec<Keypair> = (0..n).map(|i| e.investor(START, if i % 2 == 0 { SG } else { HK })).collect();
    let stranger = Env::funded(&mut e.svm);
    let lease = e.add_asset("lease", AssetKind::FixedIncome);
    let mut period = 0u32;
    let mut claimed_units = vec![0u64; n]; // units obtained through claim_units
    let mut dist_recv = vec![0u64; n];
    let mut withdrawn = 0u64;
    let mut ok = [0u32; 14];
    let v = pda(&[USDC_VAULT_SEED], &e.pid);
    let _ = v;

    for step in 0..steps {
        let action = rng.below(14) as usize;
        let cfg = e.config();
        let rounds = cfg.current_round;
        let i = rng.below(n as u64) as usize;
        let k = inv[i].insecure_clone();
        let res: Result<(), String> = match action {
            0 => e.open_offering((1 + rng.below(350)) * PRICE, 1 + rng.below(48) as i64).map(|_| ()),
            1 | 2 => {
                if rounds == 0 {
                    continue;
                }
                let r = if rng.below(8) == 0 { 1 + rng.below(rounds as u64) as u32 } else { rounds };
                let o = e.offering(r);
                let left = (o.target - o.raised) / PRICE;
                let units = match rng.below(4) {
                    0 => 1 + rng.below(400),
                    1 | 2 => left.max(1),
                    _ => (1 + rng.below(300)).min(left.max(1)),
                };
                e.subscribe(&k, r, units * PRICE)
            }
            3 => {
                let secs = match rng.below(4) {
                    0 => 600,
                    1 => 24 * 3600,
                    2 => 3 * 24 * 3600,
                    _ => REFUND_GRACE_SECS / 2 + 1,
                };
                e.warp_secs(secs);
                Ok(())
            }
            4 => {
                if rounds == 0 {
                    continue;
                }
                let r = if rng.below(4) == 0 { 1 + rng.below(rounds as u64) as u32 } else { rounds };
                let caller = if rng.below(2) == 0 { stranger.insecure_clone() } else { k.insecure_clone() };
                e.close_offering(&caller, r)
            }
            5 => {
                let cap = match rng.below(4) {
                    0 => cfg.issued_units,
                    1 => cfg.issued_units.saturating_sub(1 + rng.below(5)),
                    _ => cfg.issued_units + rng.below(700),
                };
                let r = e.attest(cap);
                assert_eq!(r.is_ok(), cap >= cfg.issued_units, "attest prediction");
                r
            }
            6 | 7 => {
                if rounds == 0 {
                    continue;
                }
                // prefer a round where this investor still has an unsettled subscription
                let mut r = 1 + rng.below(rounds as u64) as u32;
                if rng.below(4) != 0 {
                    for cand in 1..=rounds {
                        if e.sub(cand, &k.pubkey()).map(|s| !s.settled).unwrap_or(false) && e.offering(cand).status == OfferingStatus::Succeeded {
                            r = cand;
                        }
                    }
                }
                let Some(s) = e.sub(r, &k.pubkey()) else { continue };
                let o = e.offering(r);
                let me = e.inv(&k.pubkey());
                let u = s.amount / PRICE;
                let expect = o.status == OfferingStatus::Succeeded
                    && !s.settled
                    && me.eligible
                    && cfg.issued_units + u <= cfg.cap_units
                    && me.units + u <= MAX_PER_HOLDER
                    && (me.units > 0 || cfg.holder_count < MAX_HOLDERS);
                let res = e.claim_units(&k, r);
                assert_eq!(res.is_ok(), expect, "claim prediction step {step}: {}", short(&res));
                if res.is_ok() {
                    claimed_units[i] += u;
                }
                res
            }
            8 | 9 => {
                if rounds == 0 {
                    continue;
                }
                let r = 1 + rng.below(rounds as u64) as u32;
                let Some(s) = e.sub(r, &k.pubkey()) else { continue };
                let o = e.offering(r);
                let own = rng.below(2) == 0;
                let caller = if own { k.insecure_clone() } else if rng.below(2) == 0 { stranger.insecure_clone() } else { inv[(i + 1) % n].insecure_clone() };
                let expect = !s.settled
                    && match o.status {
                        OfferingStatus::Failed => true,
                        OfferingStatus::Succeeded => own || e.now() > o.closed_at + REFUND_GRACE_SECS,
                        OfferingStatus::Open => false,
                    };
                let before = e.usdc_of(&k.pubkey());
                let res = e.refund(&caller, r, &k.pubkey(), None);
                assert_eq!(res.is_ok(), expect, "refund prediction step {step}: {}", short(&res));
                if res.is_ok() {
                    assert_eq!(e.usdc_of(&k.pubkey()) - before, s.amount);
                }
                res
            }
            10 => {
                let j = (i + 1 + rng.below(n as u64 - 1) as usize) % n;
                let to = inv[j].insecure_clone();
                let have = e.inv(&k.pubkey()).units;
                let units = if have > 0 && rng.below(3) == 0 { have } else { 1 + rng.below(300) };
                e.transfer_units(&k, &to, units)
            }
            11 => {
                if rng.below(3) == 0 {
                    e.revoke(&k.pubkey());
                    Ok(())
                } else {
                    e.approve(&k.pubkey(), SG)
                }
            }
            12 => {
                if rng.below(2) == 0 {
                    period += 1;
                    let amt = 1 + rng.below(5_000 * USDC);
                    let r = e.distribute(lease, period, amt);
                    assert_eq!(r.is_ok(), cfg.issued_units > 0);
                    r
                } else {
                    let before = e.usdc_of(&k.pubkey());
                    let r = e.claim_distribution(&k);
                    if r.is_ok() {
                        dist_recv[i] += e.usdc_of(&k.pubkey()) - before;
                    }
                    r
                }
            }
            _ => {
                let amt = match rng.below(3) {
                    0 => cfg.proceeds_available,
                    1 => cfg.proceeds_available + 1,
                    _ => rng.below(cfg.proceeds_available + 1),
                };
                let r = e.withdraw_proceeds(amt);
                assert_eq!(r.is_ok(), amt <= cfg.proceeds_available, "withdraw prediction: {}", short(&r));
                if r.is_ok() {
                    withdrawn += amt;
                }
                r
            }
        };
        if res.is_ok() {
            ok[action] += 1;
        }

        // ---------------- invariants ----------------
        let cfg = e.config();
        let mut sum_units = 0u64;
        let mut holders = 0u32;
        let mut owed_dist = 0u128;
        let mut unsettled_total = 0u64;
        for (idx, k) in inv.iter().enumerate() {
            let me = e.inv(&k.pubkey());
            assert_eq!(me.units, e.shares_of(&k.pubkey()), "units == token balance");
            assert_eq!(e.token_state(&ata(&k.pubkey(), &e.shares, &t22::ID)), 2, "frozen at rest");
            assert!(me.units <= MAX_PER_HOLDER, "per-holder limit");
            sum_units += me.units;
            holders += (me.units > 0) as u32;
            owed_dist += me.pending as u128 + (me.units as u128) * (cfg.acc_per_unit - me.last_acc) / ACC_SCALE;
            let mut unsettled = 0u64;
            for r in 1..=cfg.current_round {
                if let Some(s) = e.sub(r, &k.pubkey()) {
                    if !s.settled {
                        unsettled += s.amount;
                    }
                }
            }
            unsettled_total += unsettled;
            // the investor paid exactly unit_price per unit obtained from the program, nothing else is missing
            assert_eq!(e.usdc_of(&k.pubkey()) + unsettled + claimed_units[idx] * PRICE, START + dist_recv[idx], "investor {idx} conservation at step {step}");
        }
        assert_eq!(sum_units, cfg.issued_units, "sum units == issued");
        assert_eq!(e.supply(), cfg.issued_units, "supply == issued");
        assert!(cfg.issued_units <= cfg.cap_units, "issued <= cap");
        assert_eq!(holders, cfg.holder_count, "holder_count");
        assert!(cfg.holder_count <= MAX_HOLDERS);
        assert_eq!(vault(&e), cfg.proceeds_available + unsettled_total, "usdc_vault == proceeds + unsettled (step {step})");
        assert_eq!(withdrawn + cfg.proceeds_available, cfg.issued_units * PRICE, "issuer is paid exactly for issued units");
        assert!(dvault(&e) as u128 >= owed_dist, "dist_vault solvent");
        let mut open = 0;
        for r in 1..=cfg.current_round {
            let o = e.offering(r);
            assert!(o.raised <= o.target);
            open += (o.status == OfferingStatus::Open) as u32;
            if o.status == OfferingStatus::Succeeded {
                assert_eq!(o.raised, o.target);
            }
        }
        assert_eq!(open, cfg.round_open as u32);
    }

    // ---------------- wind-down: everything unsettled goes home, issuer takes the rest ----------------
    e.warp_secs(MAX_OFFERING_SECS + REFUND_GRACE_SECS + 10);
    let cfg = e.config();
    if cfg.round_open {
        e.close_offering(&stranger, cfg.current_round).unwrap();
        e.warp_secs(REFUND_GRACE_SECS + 1); // the grace clock starts at close, not at the deadline
    }
    for k in inv.iter() {
        for r in 1..=cfg.current_round {
            if let Some(s) = e.sub(r, &k.pubkey()) {
                if !s.settled {
                    e.refund(&stranger, r, &k.pubkey(), None).unwrap();
                }
            }
        }
        let _ = e.claim_distribution(k);
    }
    let p = e.config().proceeds_available;
    e.withdraw_proceeds(p).unwrap();
    assert_eq!(vault(&e), 0, "vault drains to exactly zero");
    println!("seed {seed}: ok per action {ok:?}, rounds {}, issued {}, dist dust {}", cfg.current_round, cfg.issued_units, dvault(&e));
    ok
}

#[test]
fn fuzz_invariants() {
    let mut total = [0u32; 14];
    for seed in [1u64, 7, 42, 1337, 20261122, 99991] {
        let ok = fuzz(seed.wrapping_mul(0x9E3779B97F4A7C15) | 1, 1500);
        for i in 0..14 {
            total[i] += ok[i];
        }
    }
    println!("total ok per action: {total:?}");
    // every action type must have succeeded many times, otherwise the run proves nothing
    for (i, t) in total.iter().enumerate() {
        assert!(*t >= 10, "action {i} barely exercised: {t}");
    }
}
