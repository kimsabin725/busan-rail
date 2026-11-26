
// ===== audit8 repro tests (appended to a copy of flow.rs) =====

fn audit8_invariants(e: &Env, ws: &[&Pubkey]) {
    let c = e.config();
    let mut units = 0u64;
    let mut holders = 0u32;
    for w in ws {
        let i = e.inv(w);
        assert_eq!(i.units, e.shares_of(w), "ledger vs token balance for {w}");
        units += i.units;
        if i.units > 0 { holders += 1; }
    }
    assert_eq!(units, c.issued_units, "sum of units vs issued");
    assert_eq!(holders, c.holder_count, "holder count");
    assert!(c.issued_units <= c.cap_units);
}

#[test]
fn audit8_lender_foreclosed_on_its_own_pledge_still_forecloses_with_slots_full() {
    let mut e = Env::new();
    let l = e.investor(500 * PRICE, SG);
    let b = e.investor(500 * PRICE, HK);
    let l2 = e.investor(500 * PRICE, SG);
    let x = e.investor(0, SG);
    e.funded_round(&[(&l, 200), (&b, 100), (&l2, 100)]);
    let due = e.now() + 100;
    // L lends to B against all of B's 100 units.
    e.pledge_for(&b, &l, 100, due, PRICE, PRICE).unwrap();
    // L now tries to pledge all its units to L2: must keep one.
    expect_err(e.pledge_for(&l, &l2, 200, due, PRICE, PRICE), "LenderKeepsOne");
    e.pledge_for(&l, &l2, 199, due, PRICE, PRICE).unwrap();
    // L cannot move its last free unit.
    expect_err(e.transfer_units(&l, &x, 1), "LenderKeepsOne");
    e.warp_secs(101);
    // L2 forecloses on L: L keeps 1 unit, stays a holder.
    e.foreclose(&l2, &l.pubkey()).unwrap();
    assert_eq!(e.inv(&l.pubkey()).units, 1);
    assert_eq!(e.config().holder_count, 3);
    // Slots are full (3/3). B cannot bring a 4th holder in anyway; L forecloses on B.
    e.foreclose(&l, &b.pubkey()).unwrap();
    assert_eq!(e.inv(&l.pubkey()).units, 101);
    assert_eq!(e.open_loans(&l.pubkey()), 0);
    assert_eq!(e.open_loans(&l2.pubkey()), 0);
    audit8_invariants(&e, &[&l.pubkey(), &b.pubkey(), &l2.pubkey(), &x.pubkey()]);
}

#[test]
fn audit8_lending_counter_returns_to_zero_on_every_path() {
    let mut e = Env::new();
    let l = e.investor(500 * PRICE, SG);
    let b1 = e.investor(500 * PRICE, HK);
    let b2 = e.investor(500 * PRICE, SG);
    e.funded_round(&[(&l, 10), (&b1, 50), (&b2, 50)]);
    let due = e.now() + 100;
    e.pledge_for(&b1, &l, 20, due, PRICE, 2 * PRICE).unwrap();
    e.pledge_for(&b2, &l, 30, due, PRICE, PRICE).unwrap();
    assert_eq!(e.open_loans(&l.pubkey()), 2);
    // failed attempts do not change the count
    expect_err(e.pledge_for(&b1, &l, 1, due, PRICE, PRICE), "already in use");
    assert_eq!(e.open_loans(&l.pubkey()), 2);
    expect_err(e.foreclose(&l, &b2.pubkey()), "PledgeNotDue");
    assert_eq!(e.open_loans(&l.pubkey()), 2);
    e.repay(&b1, &l.pubkey()).unwrap();
    assert_eq!(e.open_loans(&l.pubkey()), 1);
    e.warp_secs(101);
    e.foreclose(&l, &b2.pubkey()).unwrap();
    assert_eq!(e.open_loans(&l.pubkey()), 0);
    let due2 = e.now() + 100;
    e.pledge_for(&b1, &l, 50, due2, PRICE, PRICE).unwrap();
    assert_eq!(e.open_loans(&l.pubkey()), 1);
    e.release(&l, &b1.pubkey()).unwrap();
    assert_eq!(e.open_loans(&l.pubkey()), 0);
    audit8_invariants(&e, &[&l.pubkey(), &b1.pubkey(), &b2.pubkey()]);
    // with no open loans the lender may leave entirely
    e.transfer_units(&l, &b1, 40).unwrap();
    audit8_invariants(&e, &[&l.pubkey(), &b1.pubkey(), &b2.pubkey()]);
}

#[test]
fn audit8_wrong_lending_account_is_rejected_on_transfer() {
    let mut e = Env::new();
    let l = e.investor(500 * PRICE, SG);
    let b = e.investor(500 * PRICE, HK);
    let c = e.investor(0, SG);
    e.funded_round(&[(&l, 10), (&b, 50)]);
    let due = e.now() + 100;
    e.pledge_for(&b, &l, 20, due, PRICE, PRICE).unwrap();
    let mut ix = e.transfer_ix(&l.pubkey(), &c.pubkey(), 10);
    let real = e.lending_pda(&l.pubkey());
    let fake = e.lending_pda(&c.pubkey());
    for m in ix.accounts.iter_mut().filter(|m| m.pubkey == real) { m.pubkey = fake; }
    expect_err(e.send(&[ix], &[&l, &c]), "ConstraintSeeds");
}

// Emulates a pledge that was opened on the pre-6583c61 binary (no Lending account)
// and then the program was upgraded in place.
#[test]
fn audit8_legacy_pledge_without_lending_account_is_stuck() {
    let mut e = Env::new();
    let l = e.investor(500 * PRICE, SG);
    let b = e.investor(500 * PRICE, HK);
    let c = e.investor(0, SG);
    e.funded_round(&[(&l, 10), (&b, 50)]);
    let due = e.now() + 100;
    e.pledge_for(&b, &l, 20, due, PRICE, PRICE).unwrap();
    let lending = e.lending_pda(&l.pubkey());
    let mut acct = e.svm.get_account(&lending).unwrap();
    acct.lamports = 0;
    acct.data = vec![];
    acct.owner = system_program::ID;
    e.svm.set_account(lending, acct).unwrap();
    assert_eq!(e.open_loans(&l.pubkey()), 0);
    expect_err(e.repay(&b, &l.pubkey()), "AccountNotInitialized");
    expect_err(e.release(&l, &b.pubkey()), "AccountNotInitialized");
    // lender can again sell every unit (the 7th finding re-opens for legacy pledges)
    e.transfer_units(&l, &c, 10).unwrap();
    e.warp_secs(101);
    expect_err(e.foreclose(&l, &b.pubkey()), "AccountNotInitialized");
    // borrower's pledged units stay locked
    expect_err(e.transfer_units(&b, &c, 31), "UnitsPledged");
}

