//! Third independent audit: the post-audit-2 refund rule, `raised` bookkeeping, solvency fuzz.
#![allow(dead_code, clippy::too_many_arguments)]

include!("common/harness.rs");

use std::collections::HashSet;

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
            let l: Vec<&str> = s.lines().filter(|l| l.contains("Error") || l.contains("failed")).collect();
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
    fn refund_ix(&self, caller: &Pubkey, round: u32, owner: &Pubkey, investor_of: &Pubkey, to: Option<Pubkey>) -> Instruction {
        Instruction::new_with_bytes(
            self.pid,
            &rail::instruction::Refund {}.data(),
            rail::accounts::Refund {
                caller: *caller,
                config: self.config,
                offering: self.offering_pda(round),
                subscription: self.sub_pda(round, owner),
                investor: self.investor_pda(investor_of),
                usdc_mint: self.usdc,
                owner_usdc: to.unwrap_or(ata(owner, &self.usdc, &spl::ID)),
                usdc_vault: pda(&[USDC_VAULT_SEED], &self.pid),
                token_program: spl::ID,
            }
            .to_account_metas(None),
        )
    }
    fn revoke_ix(&self, w: &Pubkey) -> Instruction {
        Instruction::new_with_bytes(
            self.pid,
            &rail::instruction::RevokeInvestor {}.data(),
            rail::accounts::RevokeInvestor { verifier: self.verifier.pubkey(), config: self.config, investor: self.investor_pda(w) }.to_account_metas(None),
        )
    }
    fn approve_ix(&self, w: &Pubkey, j: u16) -> Instruction {
        Instruction::new_with_bytes(
            self.pid,
            &rail::instruction::ApproveInvestor { jurisdiction: j }.data(),
            rail::accounts::ApproveInvestor { verifier: self.verifier.pubkey(), config: self.config, wallet: *w, investor: self.investor_pda(w), system_program: system_program::ID }.to_account_metas(None),
        )
    }
    /// Successful round, closed, nothing claimed.
    fn closed_round(&mut self, subs: &[(&Keypair, u64)]) -> u32 {
        let total: u64 = subs.iter().map(|(_, u)| u * PRICE).sum();
        let round = self.open_offering(total, 24).unwrap();
        for (k, u) in subs {
            self.subscribe(k, round, u * PRICE).unwrap();
        }
        let issuer = self.issuer.insecure_clone();
        self.close_offering(&issuer, round).unwrap();
        round
    }
}

// ---------------------------------------------------------------------------------------------
// 1. Trap attempts: eligible subscriber who cannot claim and does not sign.
// ---------------------------------------------------------------------------------------------
#[test]
fn t1_eligible_nonsigning_subscriber_is_stuck_until_the_verifier_revokes() {
    let mut e = Env::new();
    let a = e.investor(300 * PRICE, SG);
    let s = Env::funded(&mut e.svm);
    let round = e.closed_round(&[(&a, 300)]);
    // (a) cap never attested. Ten years later nobody but A can move the money.
    e.warp_secs(3650 * 24 * 3600);
    expect_err(e.claim_units(&a, round), "CapExceeded");
    expect_err(e.refund(&s, round, &a.pubkey(), None), "RefundNotAllowed");
    let issuer = e.issuer.insecure_clone();
    expect_err(e.refund(&issuer, round, &a.pubkey(), None), "RefundNotAllowed");
    let custodian = e.custodian.insecure_clone();
    expect_err(e.refund(&custodian, round, &a.pubkey(), None), "RefundNotAllowed");
    let verifier = e.verifier.insecure_clone();
    expect_err(e.refund(&verifier, round, &a.pubkey(), None), "RefundNotAllowed");
    expect_err(e.withdraw_proceeds(1), "ExceedsProceeds");
    assert_eq!(vault(&e), 300 * PRICE);
    // The only third-party exit is the verifier revoking A.
    e.revoke(&a.pubkey());
    e.refund(&s, round, &a.pubkey(), None).unwrap();
    assert_eq!((vault(&e), e.usdc_of(&a.pubkey())), (0, 300 * PRICE));
}

#[test]
fn t1b_holder_slots_full_and_per_holder_limit() {
    let mut e = Env::new();
    let h: Vec<Keypair> = (0..3).map(|_| e.investor(10 * PRICE, SG)).collect();
    e.funded_round(&[(&h[0], 1), (&h[1], 1), (&h[2], 1)]);
    assert_eq!(e.config().holder_count, 3);
    let late = e.investor(100 * PRICE, HK);
    let s = Env::funded(&mut e.svm);
    let round = e.closed_round(&[(&late, 100)]);
    e.attest(1_000).unwrap();
    expect_err(e.claim_units(&late, round), "TooManyHolders");
    e.warp_secs(REFUND_GRACE_SECS * 3);
    expect_err(e.refund(&s, round, &late.pubkey(), None), "RefundNotAllowed");
    // own exit always works
    e.refund(&late, round, &late.pubkey(), None).unwrap();
    assert_eq!(vault(&e), e.config().proceeds_available);

    // per-holder limit: subscription across two rounds, both unclaimed, 400 + 400 > 600
    let mut e = Env::new();
    let a = e.investor(800 * PRICE, SG);
    let r1 = e.closed_round(&[(&a, 400)]);
    let r2 = e.closed_round(&[(&a, 400)]); // subscribe only looks at issued units + this round
    e.attest(1_000).unwrap();
    e.claim_units(&a, r1).unwrap();
    expect_err(e.claim_units(&a, r2), "HolderLimitExceeded");
    let s = Env::funded(&mut e.svm);
    e.warp_secs(REFUND_GRACE_SECS * 3);
    expect_err(e.refund(&s, r2, &a.pubkey(), None), "RefundNotAllowed");
    e.refund(&a, r2, &a.pubkey(), None).unwrap();
    assert_eq!(vault(&e), e.config().proceeds_available);
}

// ---------------------------------------------------------------------------------------------
// 2. Grace boundary, revoke / re-approve, investor substitution.
// ---------------------------------------------------------------------------------------------
#[test]
fn t2_grace_boundary_and_reapproval() {
    let mut e = Env::new();
    let a = e.investor(100 * PRICE, SG);
    let b = e.investor(100 * PRICE, HK);
    let s = Env::funded(&mut e.svm);
    let round = e.closed_round(&[(&a, 100), (&b, 100)]);
    let closed_at = e.offering(round).closed_at;
    assert_eq!(closed_at, e.now());
    e.revoke(&a.pubkey());
    // revoked, but before the grace period: strangers still cannot
    expect_err(e.refund(&s, round, &a.pubkey(), None), "RefundNotAllowed");
    e.warp_secs(REFUND_GRACE_SECS); // now == closed_at + grace exactly
    assert_eq!(e.now(), closed_at + REFUND_GRACE_SECS);
    expect_err(e.refund(&s, round, &a.pubkey(), None), "RefundNotAllowed");
    e.warp_secs(1);
    // re-approved just past the boundary: stranger refund is off again, A can claim again
    e.approve(&a.pubkey(), SG).unwrap();
    expect_err(e.refund(&s, round, &a.pubkey(), None), "RefundNotAllowed");
    e.revoke(&a.pubkey());
    // substitution: A's subscription with B's (eligible) record, and B's subscription with A's (revoked) record
    let ix = e.refund_ix(&s.pubkey(), round, &b.pubkey(), &a.pubkey(), None);
    expect_err(e.send(&[ix], &[&s]), "ConstraintSeeds");
    let ix = e.refund_ix(&s.pubkey(), round, &a.pubkey(), &b.pubkey(), None);
    expect_err(e.send(&[ix], &[&s]), "ConstraintSeeds");
    // B (eligible) is untouched; A goes home
    expect_err(e.refund(&s, round, &b.pubkey(), None), "RefundNotAllowed");
    let raised0 = e.offering(round).raised;
    e.refund(&s, round, &a.pubkey(), None).unwrap();
    assert_eq!(e.offering(round).raised, raised0 - 100 * PRICE);
    assert_eq!(e.usdc_of(&a.pubkey()), 100 * PRICE);
    expect_err(e.refund(&s, round, &a.pubkey(), None), "AlreadySettled");
    expect_err(e.refund(&a, round, &a.pubkey(), None), "AlreadySettled");
    assert_eq!(e.offering(round).raised, raised0 - 100 * PRICE, "no double decrement");
    assert_eq!(vault(&e), 100 * PRICE);
}

// ---------------------------------------------------------------------------------------------
// 3. Verifier force-out: revoke + refund + re-approve in ONE transaction after the grace period.
// ---------------------------------------------------------------------------------------------
#[test]
fn t3_verifier_can_eject_any_unissued_subscriber_after_grace() {
    let mut e = Env::new();
    let a = e.investor(300 * PRICE, SG);
    let b = e.investor(200 * PRICE, HK);
    let round = e.closed_round(&[(&a, 300), (&b, 200)]);
    let v = e.verifier.insecure_clone();
    // before the grace period the same bundle fails
    let bundle = |e: &Env, w: &Pubkey| vec![e.revoke_ix(w), e.refund_ix(&v.pubkey(), round, w, w, None), e.approve_ix(w, SG)];
    let ixs = bundle(&e, &a.pubkey());
    expect_err(e.send(&ixs, &[&v]), "RefundNotAllowed");
    assert!(e.inv(&a.pubkey()).eligible, "bundle is atomic");
    e.warp_secs(REFUND_GRACE_SECS + 1);
    // the custodian's attestation finally arrives; A is about to claim; the verifier front-runs
    e.attest(500).unwrap();
    let ixs = bundle(&e, &a.pubkey());
    let r = e.send(&ixs, &[&v]);
    println!("verifier eject bundle: {}", short(&r));
    r.unwrap();
    assert!(e.inv(&a.pubkey()).eligible, "A looks as if nothing happened");
    expect_err(e.claim_units(&a, round), "AlreadySettled");
    assert_eq!(e.usdc_of(&a.pubkey()), 300 * PRICE);
    // A cannot come back: the round is closed
    expect_err(e.subscribe(&a, round, 300 * PRICE), "OfferingNotOpen");
    let o = e.offering(round);
    assert_eq!((o.status, o.raised, o.target), (OfferingStatus::Succeeded, 200 * PRICE, 500 * PRICE));
    // nobody gained money
    e.claim_units(&b, round).unwrap();
    assert_eq!(vault(&e), e.config().proceeds_available);
    assert_eq!(e.config().proceeds_available, 200 * PRICE);
}

// ---------------------------------------------------------------------------------------------
// 4. `raised` after close: does lowering it change any behaviour?
// ---------------------------------------------------------------------------------------------
#[test]
fn t4_raised_after_close_changes_nothing() {
    let mut e = Env::new();
    let a = e.investor(300 * PRICE, SG);
    let b = e.investor(300 * PRICE, HK);
    let s = Env::funded(&mut e.svm);
    let r1 = e.closed_round(&[(&a, 100), (&b, 100)]);
    e.refund(&a, r1, &a.pubkey(), None).unwrap();
    let o = e.offering(r1);
    assert_eq!((o.status, o.raised), (OfferingStatus::Succeeded, 100 * PRICE));
    // status cannot be re-decided now that raised < target
    expect_err(e.close_offering(&s, r1), "OfferingNotOpen");
    e.warp_secs(MAX_OFFERING_SECS);
    expect_err(e.close_offering(&s, r1), "OfferingNotOpen");
    // the freed room cannot be re-subscribed (by A, B or the issuer's shill)
    expect_err(e.subscribe(&a, r1, 100 * PRICE), "OfferingNotOpen");
    expect_err(e.subscribe(&b, r1, 100 * PRICE), "OfferingNotOpen");
    // B still claims on the half-empty "successful" round
    e.attest(100).unwrap();
    e.claim_units(&b, r1).unwrap();
    e.refund(&b, r1, &b.pubkey(), None).map(|_| ()).expect_err("claimed then refund");
    // a failed round does not touch raised
    let r2 = e.open_offering(500 * PRICE, 1).unwrap();
    e.subscribe(&a, r2, 100 * PRICE).unwrap();
    // cannot close/refund an old round to flip config.round_open while r2 is open
    expect_err(e.close_offering(&s, r1), "OfferingNotOpen");
    assert!(e.config().round_open);
    e.warp_secs(3601);
    e.close_offering(&s, r2).unwrap();
    e.refund(&s, r2, &a.pubkey(), None).unwrap();
    assert_eq!(e.offering(r2).raised, 100 * PRICE, "failed round keeps its figure (differs from succeeded rounds)");
    assert_eq!(vault(&e), e.config().proceeds_available);
}

// ---------------------------------------------------------------------------------------------
// 5. A stale, eligible, unclaimed subscription of an OLD round eats the cap attested for a NEW one.
// ---------------------------------------------------------------------------------------------
#[test]
fn t5_stale_subscription_takes_cap_meant_for_a_later_round() {
    let mut e = Env::new();
    let a = e.investor(300 * PRICE, SG);
    let b = e.investor(300 * PRICE, HK);
    let c = e.investor(300 * PRICE, SG);
    let s = Env::funded(&mut e.svm);
    let r1 = e.closed_round(&[(&a, 300), (&b, 200)]);
    e.attest(300).unwrap(); // custodian holds 300 only
    e.claim_units(&a, r1).unwrap();
    expect_err(e.claim_units(&b, r1), "CapExceeded");
    // B neither claims nor refunds. A year passes. Nobody can clear B's subscription.
    e.warp_secs(365 * 24 * 3600);
    expect_err(e.refund(&s, r1, &b.pubkey(), None), "RefundNotAllowed");
    // Round 2 for C; custodian attests +200 for it.
    let r2 = e.closed_round(&[(&c, 200)]);
    e.attest(500).unwrap();
    // B takes the new cap with the year-old subscription.
    e.claim_units(&b, r1).unwrap();
    expect_err(e.claim_units(&c, r2), "CapExceeded");
    assert_eq!(e.config().issued_units, 500);
    assert_eq!(vault(&e), e.config().proceeds_available + 200 * PRICE);
}

// ---------------------------------------------------------------------------------------------
// 6. Refund destination tricks by a stranger (accepted limitation: worse than described?).
// ---------------------------------------------------------------------------------------------
#[test]
fn t6_stranger_made_destination_with_close_authority_and_delegate() {
    let mut e = Env::new();
    let a = e.investor(100 * PRICE, SG);
    let s = Env::funded(&mut e.svm);
    let round = e.open_offering(500 * PRICE, 1).unwrap();
    e.subscribe(&a, round, 100 * PRICE).unwrap();
    e.warp_secs(3601);
    e.close_offering(&s, round).unwrap();
    // stranger builds a token account it owns, delegates to itself, keeps close authority, then hands ownership to A
    let acct = Keypair::new();
    let rent = e.svm.minimum_balance_for_rent_exemption(165usize);
    let usdc = e.usdc;
    let ixs = [
        anchor_lang::solana_program::system_instruction::create_account(&s.pubkey(), &acct.pubkey(), rent, 165, &spl::ID),
        spl::instruction::initialize_account3(&spl::ID, &acct.pubkey(), &usdc, &s.pubkey()).unwrap(),
        spl::instruction::approve(&spl::ID, &acct.pubkey(), &s.pubkey(), &s.pubkey(), &[], u64::MAX).unwrap(),
        spl::instruction::set_authority(&spl::ID, &acct.pubkey(), Some(&s.pubkey()), spl::instruction::AuthorityType::CloseAccount, &s.pubkey(), &[]).unwrap(),
        spl::instruction::set_authority(&spl::ID, &acct.pubkey(), Some(&a.pubkey()), spl::instruction::AuthorityType::AccountOwner, &s.pubkey(), &[]).unwrap(),
    ];
    e.send(&ixs, &[&s, &acct]).unwrap();
    let r = e.refund(&s, round, &a.pubkey(), Some(acct.pubkey()));
    println!("refund into stranger-made account: {}", short(&r));
    r.unwrap();
    assert_eq!(e.token_amount(&acct.pubkey()), 100 * PRICE);
    // can the stranger pull it out?
    let dest = e.fund_usdc(&s.pubkey(), 0);
    let pull = spl::instruction::transfer(&spl::ID, &acct.pubkey(), &dest, &s.pubkey(), &[], 100 * PRICE).unwrap();
    let r1 = e.send(&[pull], &[&s]);
    let close = spl::instruction::close_account(&spl::ID, &acct.pubkey(), &s.pubkey(), &s.pubkey(), &[]).unwrap();
    let r2 = e.send(&[close], &[&s]);
    println!("stranger delegate pull: {} / close: {}", short(&r1), short(&r2));
    assert!(r1.is_err() && r2.is_err());
    // A can
    let home = ata(&a.pubkey(), &e.usdc, &spl::ID);
    let mv = spl::instruction::transfer(&spl::ID, &acct.pubkey(), &home, &a.pubkey(), &[], 100 * PRICE).unwrap();
    e.send(&[mv], &[&a]).unwrap();
    assert_eq!(e.usdc_of(&a.pubkey()), 100 * PRICE);
}

// ---------------------------------------------------------------------------------------------
// 7. Misc: approve of the all-zero wallet re-initializes; distribution rounding; tiny deposits.
// ---------------------------------------------------------------------------------------------
#[test]
fn t7_misc() {
    let mut e = Env::new();
    // rounding: 3 holders with 1/1/1 of 3 units, deposit 10 base units -> each gets 3, 1 stays
    let h: Vec<Keypair> = (0..3).map(|_| e.investor(10 * PRICE, SG)).collect();
    e.funded_round(&[(&h[0], 1), (&h[1], 1), (&h[2], 1)]);
    let lease = e.add_asset("lease", AssetKind::FixedIncome);
    e.distribute(lease, 1, 10).unwrap();
    for k in &h {
        let b = e.usdc_of(&k.pubkey());
        e.claim_distribution(k).unwrap();
        assert_eq!(e.usdc_of(&k.pubkey()) - b, 3);
    }
    assert_eq!(dvault(&e), 1);
    // checkpoint splitting never pays more than one-shot accrual
    e.distribute(lease, 2, 7).unwrap(); // 2.333 each
    e.transfer_units(&h[0], &h[1], 1).unwrap(); // h0: pending 2, h1: pending 2, units 2
    e.distribute(lease, 3, 7).unwrap(); // 2.333 per unit: h1 4 (floor 4.66), h2 total floor(4.666)=4
    let mut paid = 0;
    for k in &h {
        let b = e.usdc_of(&k.pubkey());
        let _ = e.claim_distribution(k);
        paid += e.usdc_of(&k.pubkey()) - b;
    }
    println!("paid {paid} of 14, dust {}", dvault(&e));
    assert!(paid <= 14 && dvault(&e) == 1 + 14 - paid);
}

// ---------------------------------------------------------------------------------------------
// 8. Randomized multi-round invariants with the new refund rule.
// ---------------------------------------------------------------------------------------------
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
const NA: usize = 15;

fn fuzz(seed: u64, steps: usize) -> [u32; NA] {
    let mut rng = Rng(seed);
    let mut e = Env::new();
    let n = 6usize;
    let inv: Vec<Keypair> = (0..n).map(|i| e.investor(START, if i % 2 == 0 { SG } else { HK })).collect();
    let stranger = Env::funded(&mut e.svm);
    let lease = e.add_asset("lease", AssetKind::FixedIncome);
    let mut period = 0u32;
    let mut claimed_units = vec![0u64; n];
    let mut dist_recv = vec![0u64; n];
    let mut withdrawn = 0u64;
    let mut refunded: HashSet<(u32, usize)> = HashSet::new();
    let mut stranger_refunds = 0u32;
    let mut ok = [0u32; NA];

    for step in 0..steps {
        let action = rng.below(NA as u64) as usize;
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
                let left = o.target.saturating_sub(o.raised) / PRICE;
                let units = match rng.below(4) {
                    0 => 1 + rng.below(400),
                    1 | 2 => left.max(1),
                    _ => (1 + rng.below(300)).min(left.max(1)),
                };
                let res = e.subscribe(&k, r, units * PRICE);
                if o.status != OfferingStatus::Open {
                    assert!(res.is_err(), "subscribed into a closed round (raised {} target {})", o.raised, o.target);
                }
                res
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
                let before = e.offering(r).status;
                let res = e.close_offering(&caller, r);
                if before != OfferingStatus::Open {
                    assert!(res.is_err(), "closed round re-closed");
                }
                res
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
            8 | 9 | 14 => {
                if rounds == 0 {
                    continue;
                }
                let mut r = 1 + rng.below(rounds as u64) as u32;
                if action == 14 {
                    // hunt for an unsettled subscription in a succeeded round and try as a stranger
                    for cand in 1..=rounds {
                        if e.sub(cand, &k.pubkey()).map(|s| !s.settled).unwrap_or(false) && e.offering(cand).status == OfferingStatus::Succeeded {
                            r = cand;
                        }
                    }
                }
                let Some(s) = e.sub(r, &k.pubkey()) else { continue };
                let o = e.offering(r);
                let own = action != 14 && rng.below(2) == 0;
                let caller = if own {
                    k.insecure_clone()
                } else {
                    match rng.below(4) {
                        0 => stranger.insecure_clone(),
                        1 => e.issuer.insecure_clone(),
                        2 => e.verifier.insecure_clone(),
                        _ => inv[(i + 1) % n].insecure_clone(),
                    }
                };
                let me = e.inv(&k.pubkey());
                let late = e.now() > o.closed_at + REFUND_GRACE_SECS;
                let expect = !s.settled
                    && match o.status {
                        OfferingStatus::Failed => true,
                        OfferingStatus::Succeeded => own || (late && !me.eligible),
                        OfferingStatus::Open => false,
                    };
                let before = e.usdc_of(&k.pubkey());
                let cacct = ata(&caller.pubkey(), &e.usdc, &spl::ID);
                let caller_before = e.svm.get_account(&cacct).map(|_| e.token_amount(&cacct));
                let res = e.refund(&caller, r, &k.pubkey(), None);
                assert_eq!(res.is_ok(), expect, "refund prediction step {step}: {}", short(&res));
                if res.is_ok() {
                    assert_eq!(e.usdc_of(&k.pubkey()) - before, s.amount);
                    if !own {
                        assert_eq!(e.svm.get_account(&cacct).map(|_| e.token_amount(&cacct)), caller_before);
                        stranger_refunds += (o.status == OfferingStatus::Succeeded) as u32;
                    }
                    let o2 = e.offering(r);
                    if o.status == OfferingStatus::Succeeded {
                        assert_eq!(o2.raised, o.raised - s.amount, "raised follows the refund");
                    } else {
                        assert_eq!(o2.raised, o.raised);
                    }
                    assert_eq!(o2.status, o.status);
                    refunded.insert((r, i));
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
                if rng.below(2) == 0 {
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
        let mut kept = vec![0u64; cfg.current_round as usize + 1]; // per round: money not refunded
        let mut all = vec![0u64; cfg.current_round as usize + 1];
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
                    all[r as usize] += s.amount;
                    if !refunded.contains(&(r, idx)) {
                        kept[r as usize] += s.amount;
                    }
                }
            }
            unsettled_total += unsettled;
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
            match o.status {
                OfferingStatus::Succeeded => assert_eq!(o.raised, kept[r as usize], "succeeded round: raised == money that stayed"),
                _ => assert_eq!(o.raised, all[r as usize], "open/failed round: raised == everything subscribed"),
            }
        }
        assert_eq!(open, cfg.round_open as u32);
    }

    // ---------------- wind-down ----------------
    e.warp_secs(MAX_OFFERING_SECS + REFUND_GRACE_SECS + 10);
    let cfg = e.config();
    if cfg.round_open {
        e.close_offering(&stranger, cfg.current_round).unwrap();
    }
    for k in inv.iter() {
        for r in 1..=cfg.current_round {
            if let Some(s) = e.sub(r, &k.pubkey()) {
                if !s.settled {
                    e.refund(k, r, &k.pubkey(), None).unwrap();
                }
            }
        }
        let _ = e.claim_distribution(k);
    }
    let p = e.config().proceeds_available;
    e.withdraw_proceeds(p).unwrap();
    assert_eq!(vault(&e), 0, "vault drains to exactly zero");
    println!("seed {seed}: ok per action {ok:?}, stranger refunds on succeeded rounds {stranger_refunds}, rounds {}, issued {}, dist dust {}", cfg.current_round, cfg.issued_units, dvault(&e));
    ok[NA - 1] = ok[NA - 1].max(0);
    let mut out = ok;
    out[0] += 0;
    STRANGER.fetch_add(stranger_refunds, std::sync::atomic::Ordering::Relaxed);
    out
}

static STRANGER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

#[test]
fn fuzz_invariants() {
    let mut total = [0u32; NA];
    for seed in [1u64, 7, 42, 1337, 20261122, 99991, 3, 20261123] {
        let ok = fuzz(seed.wrapping_mul(0x9E3779B97F4A7C15) | 1, 1500);
        for i in 0..NA {
            total[i] += ok[i];
        }
    }
    let sr = STRANGER.load(std::sync::atomic::Ordering::Relaxed);
    println!("total ok per action: {total:?}; stranger refunds on succeeded rounds: {sr}");
    for (i, t) in total.iter().enumerate() {
        assert!(*t >= 10, "action {i} barely exercised: {t}");
    }
    assert!(sr >= 10, "late+revoked stranger refund barely exercised: {sr}");
}
