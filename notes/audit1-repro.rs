//! Independent audit reproductions (harness copied from flow.rs lines 1-452).

use {
    anchor_lang::{
        prelude::{Clock, Pubkey},
        solana_program::{instruction::Instruction, system_program},
        AccountDeserialize, InstructionData, ToAccountMetas,
    },
    anchor_spl::{
        associated_token::{get_associated_token_address_with_program_id as ata, spl_associated_token_account::instruction::create_associated_token_account as create_ata},
        compat::{spl_token_2022_interface as t22, spl_token_interface as spl},
    },
    litesvm::LiteSVM,
    rail::{constants::*, state::*},
    solana_keypair::Keypair,
    solana_message::{Message, VersionedMessage},
    solana_signer::Signer,
    solana_transaction::versioned::VersionedTransaction,
};

const USDC: u64 = 1_000_000;
const PRICE: u64 = 1_000 * USDC; // 1,000 USDC per unit
const MAX_HOLDERS: u32 = 3;
const MAX_PER_HOLDER: u64 = 600;
const SG: u16 = 702;
const HK: u16 = 344;
const KR: u16 = 410;

struct Env {
    svm: LiteSVM,
    pid: Pubkey,
    issuer: Keypair,
    verifier: Keypair,
    custodian: Keypair,
    reporter: Keypair,
    usdc: Pubkey,
    config: Pubkey,
    shares: Pubkey,
}

fn pda(seeds: &[&[u8]], pid: &Pubkey) -> Pubkey {
    Pubkey::find_program_address(seeds, pid).0
}

fn programdata(pid: &Pubkey) -> Pubkey {
    Pubkey::find_program_address(&[pid.as_ref()], &anchor_lang::solana_program::bpf_loader_upgradeable::ID).0
}

fn expect_err(r: Result<(), String>, needle: &str) {
    let e = r.expect_err("expected rejection");
    assert!(e.contains(needle), "expected `{needle}` in:\n{e}");
}

impl Env {
    fn send(&mut self, ixs: &[Instruction], signers: &[&Keypair]) -> Result<(), String> {
        let bh = self.svm.latest_blockhash();
        let msg = Message::new_with_blockhash(ixs, Some(&signers[0].pubkey()), &bh);
        let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), signers).unwrap();
        let r = self.svm.send_transaction(tx).map(|_| ()).map_err(|e| format!("{:?} {}", e.err, e.meta.logs.join("\n")));
        self.svm.expire_blockhash();
        r
    }

    fn funded(svm: &mut LiteSVM) -> Keypair {
        let k = Keypair::new();
        svm.airdrop(&k.pubkey(), 100_000_000_000).unwrap();
        k
    }

    fn new() -> Self {
        let pid = rail::id();
        let mut svm = LiteSVM::new();
        svm.add_program(pid, include_bytes!(concat!(env!("CARGO_TARGET_TMPDIR"), "/../deploy/rail.so"))).unwrap();
        let issuer = Self::funded(&mut svm);
        let verifier = Self::funded(&mut svm);
        let custodian = Self::funded(&mut svm);
        let reporter = Self::funded(&mut svm);
        // LiteSVM loads programs with no upgrade authority; make `issuer` the upgrade authority.
        let pd = programdata(&pid);
        let mut acct = svm.get_account(&pd).unwrap();
        acct.data[12] = 1;
        acct.data[13..45].copy_from_slice(issuer.pubkey().as_ref());
        svm.set_account(pd, acct).unwrap();
        let mut e = Env { svm, pid, issuer, verifier, custodian, reporter, usdc: Pubkey::default(), config: pda(&[CONFIG_SEED], &pid), shares: pda(&[SHARE_MINT_SEED], &pid) };
        e.usdc = e.classic_mint(6);
        let issuer = e.issuer.insecure_clone();
        e.initialize_as(&issuer).unwrap();
        e
    }

    fn classic_mint(&mut self, decimals: u8) -> Pubkey {
        let m = Keypair::new();
        let rent = self.svm.minimum_balance_for_rent_exemption(82usize);
        let issuer = self.issuer.insecure_clone();
        let ixs = [
            anchor_lang::solana_program::system_instruction::create_account(&issuer.pubkey(), &m.pubkey(), rent, 82u64, &spl::ID),
            spl::instruction::initialize_mint2(&spl::ID, &m.pubkey(), &issuer.pubkey(), None, decimals).unwrap(),
        ];
        self.send(&ixs, &[&issuer, &m]).unwrap();
        m.pubkey()
    }

    fn fund_usdc(&mut self, owner: &Pubkey, amount: u64) -> Pubkey {
        let issuer = self.issuer.insecure_clone();
        let a = ata(owner, &self.usdc, &spl::ID);
        if self.svm.get_account(&a).is_none() {
            let usdc = self.usdc;
            self.send(&[create_ata(&issuer.pubkey(), owner, &usdc, &spl::ID)], &[&issuer]).unwrap();
        }
        if amount > 0 {
            let ix = spl::instruction::mint_to(&spl::ID, &self.usdc, &a, &issuer.pubkey(), &[], amount).unwrap();
            self.send(&[ix], &[&issuer]).unwrap();
        }
        a
    }

    fn initialize_as(&mut self, who: &Keypair) -> Result<(), String> {
        let ix = Instruction::new_with_bytes(
            self.pid,
            &rail::instruction::Initialize {
                unit_price: PRICE,
                max_holders: MAX_HOLDERS,
                max_units_per_holder: MAX_PER_HOLDER,
                verifier: self.verifier.pubkey(),
                custodian: self.custodian.pubkey(),
                reporter: self.reporter.pubkey(),
            }
            .data(),
            rail::accounts::Initialize {
                issuer: who.pubkey(),
                program: self.pid,
                program_data: programdata(&self.pid),
                config: self.config,
                usdc_mint: self.usdc,
                share_mint: self.shares,
                usdc_vault: pda(&[USDC_VAULT_SEED], &self.pid),
                dist_vault: pda(&[DIST_VAULT_SEED], &self.pid),
                token_program: spl::ID,
                token_2022_program: t22::ID,
                system_program: system_program::ID,
            }
            .to_account_metas(None),
        );
        self.send(&[ix], &[who])
    }

    fn investor_pda(&self, w: &Pubkey) -> Pubkey {
        pda(&[INVESTOR_SEED, w.as_ref()], &self.pid)
    }

    fn offering_pda(&self, round: u32) -> Pubkey {
        pda(&[OFFERING_SEED, &round.to_le_bytes()], &self.pid)
    }

    fn sub_pda(&self, round: u32, w: &Pubkey) -> Pubkey {
        pda(&[SUBSCRIPTION_SEED, &round.to_le_bytes(), w.as_ref()], &self.pid)
    }

    /// A wallet with USDC and a (frozen) share account. Not yet admitted.
    fn wallet(&mut self, usdc: u64) -> Keypair {
        let k = Self::funded(&mut self.svm);
        self.fund_usdc(&k.pubkey(), usdc);
        let issuer = self.issuer.insecure_clone();
        let shares = self.shares;
        self.send(&[create_ata(&issuer.pubkey(), &k.pubkey(), &shares, &t22::ID)], &[&issuer]).unwrap();
        k
    }

    fn approve_as(&mut self, signer: &Keypair, w: &Pubkey, jurisdiction: u16) -> Result<(), String> {
        let ix = Instruction::new_with_bytes(
            self.pid,
            &rail::instruction::ApproveInvestor { jurisdiction }.data(),
            rail::accounts::ApproveInvestor { verifier: signer.pubkey(), config: self.config, wallet: *w, investor: self.investor_pda(w), system_program: system_program::ID }.to_account_metas(None),
        );
        self.send(&[ix], &[signer])
    }

    fn approve(&mut self, w: &Pubkey, jurisdiction: u16) -> Result<(), String> {
        let v = self.verifier.insecure_clone();
        self.approve_as(&v, w, jurisdiction)
    }

    fn revoke(&mut self, w: &Pubkey) {
        let v = self.verifier.insecure_clone();
        let ix = Instruction::new_with_bytes(
            self.pid,
            &rail::instruction::RevokeInvestor {}.data(),
            rail::accounts::RevokeInvestor { verifier: v.pubkey(), config: self.config, investor: self.investor_pda(w) }.to_account_metas(None),
        );
        self.send(&[ix], &[&v]).unwrap();
    }

    /// Admitted offshore investor.
    fn investor(&mut self, usdc: u64, jurisdiction: u16) -> Keypair {
        let k = self.wallet(usdc);
        self.approve(&k.pubkey(), jurisdiction).unwrap();
        k
    }

    fn now(&self) -> i64 {
        self.svm.get_sysvar::<Clock>().unix_timestamp
    }

    fn warp_secs(&mut self, secs: i64) {
        let mut c = self.svm.get_sysvar::<Clock>();
        c.unix_timestamp += secs;
        c.slot += 1;
        self.svm.set_sysvar(&c);
        self.svm.expire_blockhash();
    }

    fn config(&self) -> Config {
        Config::try_deserialize(&mut self.svm.get_account(&self.config).unwrap().data.as_slice()).unwrap()
    }

    fn inv(&self, w: &Pubkey) -> Investor {
        Investor::try_deserialize(&mut self.svm.get_account(&self.investor_pda(w)).unwrap().data.as_slice()).unwrap()
    }

    fn offering(&self, round: u32) -> Offering {
        Offering::try_deserialize(&mut self.svm.get_account(&self.offering_pda(round)).unwrap().data.as_slice()).unwrap()
    }

    fn open_offering(&mut self, target: u64, hours: i64) -> Result<u32, String> {
        let issuer = self.issuer.insecure_clone();
        let round = self.config().current_round + 1;
        let ix = Instruction::new_with_bytes(
            self.pid,
            &rail::instruction::OpenOffering { target, deadline: self.now() + hours * 3600 }.data(),
            rail::accounts::OpenOffering { issuer: issuer.pubkey(), config: self.config, offering: self.offering_pda(round), system_program: system_program::ID }.to_account_metas(None),
        );
        self.send(&[ix], &[&issuer]).map(|_| round)
    }

    fn subscribe(&mut self, k: &Keypair, round: u32, amount: u64) -> Result<(), String> {
        let ix = Instruction::new_with_bytes(
            self.pid,
            &rail::instruction::Subscribe { amount }.data(),
            rail::accounts::Subscribe {
                owner: k.pubkey(),
                config: self.config,
                investor: self.investor_pda(&k.pubkey()),
                offering: self.offering_pda(round),
                subscription: self.sub_pda(round, &k.pubkey()),
                usdc_mint: self.usdc,
                owner_usdc: ata(&k.pubkey(), &self.usdc, &spl::ID),
                usdc_vault: pda(&[USDC_VAULT_SEED], &self.pid),
                token_program: spl::ID,
                system_program: system_program::ID,
            }
            .to_account_metas(None),
        );
        self.send(&[ix], &[k])
    }

    fn close_offering(&mut self, caller: &Keypair, round: u32) -> Result<(), String> {
        let ix = Instruction::new_with_bytes(
            self.pid,
            &rail::instruction::CloseOffering {}.data(),
            rail::accounts::CloseOffering { caller: caller.pubkey(), config: self.config, offering: self.offering_pda(round) }.to_account_metas(None),
        );
        self.send(&[ix], &[caller])
    }

    fn refund(&mut self, caller: &Keypair, round: u32, owner: &Pubkey, to: Option<Pubkey>) -> Result<(), String> {
        let ix = Instruction::new_with_bytes(
            self.pid,
            &rail::instruction::Refund {}.data(),
            rail::accounts::Refund {
                caller: caller.pubkey(),
                config: self.config,
                offering: self.offering_pda(round),
                subscription: self.sub_pda(round, owner),
                usdc_mint: self.usdc,
                owner_usdc: to.unwrap_or(ata(owner, &self.usdc, &spl::ID)),
                usdc_vault: pda(&[USDC_VAULT_SEED], &self.pid),
                token_program: spl::ID,
            }
            .to_account_metas(None),
        );
        self.send(&[ix], &[caller])
    }

    fn attest_as(&mut self, signer: &Keypair, cap_units: u64) -> Result<(), String> {
        let ix = Instruction::new_with_bytes(
            self.pid,
            &rail::instruction::AttestHoldings { cap_units }.data(),
            rail::accounts::AttestHoldings { custodian: signer.pubkey(), config: self.config }.to_account_metas(None),
        );
        self.send(&[ix], &[signer])
    }

    fn attest(&mut self, cap_units: u64) -> Result<(), String> {
        let c = self.custodian.insecure_clone();
        self.attest_as(&c, cap_units)
    }

    fn claim_units(&mut self, k: &Keypair, round: u32) -> Result<(), String> {
        let ix = Instruction::new_with_bytes(
            self.pid,
            &rail::instruction::ClaimUnits {}.data(),
            rail::accounts::ClaimUnits {
                owner: k.pubkey(),
                config: self.config,
                investor: self.investor_pda(&k.pubkey()),
                offering: self.offering_pda(round),
                subscription: self.sub_pda(round, &k.pubkey()),
                share_mint: self.shares,
                owner_shares: ata(&k.pubkey(), &self.shares, &t22::ID),
                token_2022_program: t22::ID,
            }
            .to_account_metas(None),
        );
        self.send(&[ix], &[k])
    }

    fn transfer_units(&mut self, from: &Keypair, to: &Pubkey, units: u64) -> Result<(), String> {
        let ix = Instruction::new_with_bytes(
            self.pid,
            &rail::instruction::TransferUnits { units }.data(),
            rail::accounts::TransferUnits {
                owner: from.pubkey(),
                config: self.config,
                from_investor: self.investor_pda(&from.pubkey()),
                to_investor: self.investor_pda(to),
                share_mint: self.shares,
                from_shares: ata(&from.pubkey(), &self.shares, &t22::ID),
                to_shares: ata(to, &self.shares, &t22::ID),
                token_2022_program: t22::ID,
            }
            .to_account_metas(None),
        );
        self.send(&[ix], &[from])
    }

    fn add_asset(&mut self, name: &str, kind: AssetKind) -> u32 {
        let issuer = self.issuer.insecure_clone();
        let id = self.config().asset_count + 1;
        let ix = Instruction::new_with_bytes(
            self.pid,
            &rail::instruction::AddAsset { name: name.into(), kind }.data(),
            rail::accounts::AddAsset { issuer: issuer.pubkey(), config: self.config, asset: pda(&[ASSET_SEED, &id.to_le_bytes()], &self.pid), system_program: system_program::ID }.to_account_metas(None),
        );
        self.send(&[ix], &[&issuer]).unwrap();
        id
    }

    fn report_pda(&self, asset_id: u32, period: u32) -> Pubkey {
        pda(&[REPORT_SEED, &asset_id.to_le_bytes(), &period.to_le_bytes()], &self.pid)
    }

    fn submit_report_as(&mut self, signer: &Keypair, asset_id: u32, period: u32, hash: [u8; 32]) -> Result<(), String> {
        let ix = Instruction::new_with_bytes(
            self.pid,
            &rail::instruction::SubmitReport { asset_id, period, hash }.data(),
            rail::accounts::SubmitReport {
                reporter: signer.pubkey(),
                config: self.config,
                asset: pda(&[ASSET_SEED, &asset_id.to_le_bytes()], &self.pid),
                report: self.report_pda(asset_id, period),
                system_program: system_program::ID,
            }
            .to_account_metas(None),
        );
        self.send(&[ix], &[signer])
    }

    fn distribute(&mut self, asset_id: u32, period: u32, amount: u64) -> Result<(), String> {
        let issuer = self.issuer.insecure_clone();
        let src = self.fund_usdc(&issuer.pubkey(), amount);
        let report = self.report_pda(asset_id, period);
        let ix = Instruction::new_with_bytes(
            self.pid,
            &rail::instruction::DepositDistribution { asset_id, period, amount }.data(),
            rail::accounts::DepositDistribution {
                issuer: issuer.pubkey(),
                config: self.config,
                asset: pda(&[ASSET_SEED, &asset_id.to_le_bytes()], &self.pid),
                report: self.svm.get_account(&report).map(|_| report),
                usdc_mint: self.usdc,
                issuer_usdc: src,
                dist_vault: pda(&[DIST_VAULT_SEED], &self.pid),
                token_program: spl::ID,
            }
            .to_account_metas(None),
        );
        self.send(&[ix], &[&issuer])
    }

    fn claim_distribution(&mut self, k: &Keypair) -> Result<(), String> {
        let ix = Instruction::new_with_bytes(
            self.pid,
            &rail::instruction::ClaimDistribution {}.data(),
            rail::accounts::ClaimDistribution {
                owner: k.pubkey(),
                config: self.config,
                investor: self.investor_pda(&k.pubkey()),
                usdc_mint: self.usdc,
                owner_usdc: ata(&k.pubkey(), &self.usdc, &spl::ID),
                dist_vault: pda(&[DIST_VAULT_SEED], &self.pid),
                token_program: spl::ID,
            }
            .to_account_metas(None),
        );
        self.send(&[ix], &[k])
    }

    fn withdraw_proceeds(&mut self, amount: u64) -> Result<(), String> {
        let issuer = self.issuer.insecure_clone();
        let to = self.fund_usdc(&issuer.pubkey(), 0);
        let ix = Instruction::new_with_bytes(
            self.pid,
            &rail::instruction::WithdrawProceeds { amount }.data(),
            rail::accounts::WithdrawProceeds { issuer: issuer.pubkey(), config: self.config, usdc_mint: self.usdc, usdc_vault: pda(&[USDC_VAULT_SEED], &self.pid), to, token_program: spl::ID }.to_account_metas(None),
        );
        self.send(&[ix], &[&issuer])
    }

    fn token_amount(&self, acct: &Pubkey) -> u64 {
        u64::from_le_bytes(self.svm.get_account(acct).unwrap().data[64..72].try_into().unwrap())
    }

    fn token_state(&self, acct: &Pubkey) -> u8 {
        self.svm.get_account(acct).unwrap().data[108]
    }

    fn usdc_of(&self, w: &Pubkey) -> u64 {
        self.token_amount(&ata(w, &self.usdc, &spl::ID))
    }

    fn shares_of(&self, w: &Pubkey) -> u64 {
        self.token_amount(&ata(w, &self.shares, &t22::ID))
    }

    /// A successful round in which each (investor, units) subscribes and claims.
    fn funded_round(&mut self, subs: &[(&Keypair, u64)]) -> u32 {
        let total: u64 = subs.iter().map(|(_, u)| u * PRICE).sum();
        let round = self.open_offering(total, 24).unwrap();
        for (k, u) in subs {
            self.subscribe(k, round, u * PRICE).unwrap();
        }
        let issuer = self.issuer.insecure_clone();
        self.close_offering(&issuer, round).unwrap();
        let units: u64 = subs.iter().map(|(_, u)| *u).sum();
        let cap = self.config().issued_units + units;
        self.attest(cap).unwrap();
        for (k, _) in subs {
            self.claim_units(k, round).unwrap();
        }
        round
    }
}

// =============================== audit reproductions ======================================== //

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
            let l: Vec<&str> = s.lines().filter(|l| l.contains("Error") || l.contains("failed") || l.contains("custom program error")).collect();
            format!("ERR {} | {}", s.lines().next().unwrap_or(""), l.join(" | "))
        }
    }
}

/// Env without initialize; options for setup attacks.
fn boot(prefund: bool, decimals: u8, same_roles: bool) -> (Env, Result<(), String>) {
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
    if same_roles {
        e.verifier = e.issuer.insecure_clone();
        e.custodian = e.issuer.insecure_clone();
        e.reporter = e.issuer.insecure_clone();
    }
    e.usdc = e.classic_mint(decimals);
    if prefund {
        for seed in [CONFIG_SEED, SHARE_MINT_SEED, USDC_VAULT_SEED, DIST_VAULT_SEED] {
            e.svm.airdrop(&pda(&[seed], &pid), 890_880).unwrap();
        }
        // and one over-funded
        e.svm.airdrop(&pda(&[SHARE_MINT_SEED], &pid), 50_000_000).unwrap();
    }
    let issuer = e.issuer.insecure_clone();
    let r = e.initialize_as(&issuer);
    (e, r)
}

// ---- F1: subscribers of a SUCCEEDED round who cannot claim lose their USDC to the issuer ---- //

#[test]
fn f1a_custodian_never_attests_issuer_takes_all_no_refund() {
    let mut e = Env::new();
    let a = e.investor(300 * PRICE, SG);
    let b = e.investor(200 * PRICE, HK);
    let round = e.open_offering(500 * PRICE, 24).unwrap();
    e.subscribe(&a, round, 300 * PRICE).unwrap();
    e.subscribe(&b, round, 200 * PRICE).unwrap();
    let issuer = e.issuer.insecure_clone();
    e.close_offering(&issuer, round).unwrap();
    // custodian never attests (cap_units == 0). Issuer withdraws everything anyway.
    e.withdraw_proceeds(500 * PRICE).unwrap();
    assert_eq!(vault(&e), 0);
    assert_eq!(e.usdc_of(&issuer.pubkey()), 500 * PRICE);
    expect_err(e.claim_units(&a, round), "CapExceeded");
    let stranger = Env::funded(&mut e.svm);
    expect_err(e.refund(&stranger, round, &a.pubkey(), None), "OfferingNotFailed");
    assert_eq!((e.usdc_of(&a.pubkey()), e.shares_of(&a.pubkey()), e.config().issued_units), (0, 0, 0));
}

#[test]
fn f1b_revoked_after_subscribing_money_goes_to_issuer() {
    let mut e = Env::new();
    let a = e.investor(100 * PRICE, SG);
    let round = e.open_offering(100 * PRICE, 24).unwrap();
    e.subscribe(&a, round, 100 * PRICE).unwrap();
    let issuer = e.issuer.insecure_clone();
    e.close_offering(&issuer, round).unwrap();
    e.attest(100).unwrap();
    e.revoke(&a.pubkey());
    expect_err(e.claim_units(&a, round), "NotEligible");
    expect_err(e.refund(&issuer, round, &a.pubkey(), None), "OfferingNotFailed");
    e.withdraw_proceeds(100 * PRICE).unwrap();
    assert_eq!((vault(&e), e.usdc_of(&a.pubkey()), e.shares_of(&a.pubkey())), (0, 0, 0));
}

#[test]
fn f1c_oversubscription_and_limits_strand_money() {
    let mut e = Env::new();
    // per-holder limit is 600: A subscribes for 700 units -> can never claim, not even partially.
    let a = e.investor(700 * PRICE, SG);
    let round = e.open_offering(100 * PRICE, 24).unwrap();
    e.subscribe(&a, round, 700 * PRICE).unwrap(); // raised 7x the target; nothing stops it
    assert_eq!(e.offering(round).raised, 700 * PRICE);
    let issuer = e.issuer.insecure_clone();
    e.close_offering(&issuer, round).unwrap();
    e.attest(10_000).unwrap();
    expect_err(e.claim_units(&a, round), "HolderLimitExceeded");
    e.withdraw_proceeds(700 * PRICE).unwrap();
    assert_eq!((vault(&e), e.usdc_of(&a.pubkey())), (0, 0));

    // holder cap 3: the 4th subscriber of a successful round can never claim.
    let mut e = Env::new();
    let ks: Vec<Keypair> = (0..4).map(|_| e.investor(10 * PRICE, SG)).collect();
    let round = e.open_offering(40 * PRICE, 24).unwrap();
    for k in &ks {
        e.subscribe(k, round, 10 * PRICE).unwrap();
    }
    let issuer = e.issuer.insecure_clone();
    e.close_offering(&issuer, round).unwrap();
    e.attest(40).unwrap();
    for k in &ks[..3] {
        e.claim_units(k, round).unwrap();
    }
    expect_err(e.claim_units(&ks[3], round), "TooManyHolders");
    e.withdraw_proceeds(40 * PRICE).unwrap();
    assert_eq!(vault(&e), 0);
}

#[test]
fn f1d_cap_can_be_set_to_issued_stranding_pending_claims_and_early_claimer_takes_whole_distribution() {
    let mut e = Env::new();
    let a = e.investor(100 * PRICE, SG);
    let b = e.investor(100 * PRICE, HK);
    let round = e.open_offering(200 * PRICE, 24).unwrap();
    e.subscribe(&a, round, 100 * PRICE).unwrap();
    e.subscribe(&b, round, 100 * PRICE).unwrap();
    let issuer = e.issuer.insecure_clone();
    e.close_offering(&issuer, round).unwrap();
    e.attest(200).unwrap();
    e.claim_units(&a, round).unwrap();
    e.attest(100).unwrap(); // lowered to issued: B is now locked out
    expect_err(e.claim_units(&b, round), "CapExceeded");
    let lease = e.add_asset("lease", AssetKind::FixedIncome);
    e.distribute(lease, 1, 1_000 * USDC).unwrap();
    let a0 = e.usdc_of(&a.pubkey());
    e.claim_distribution(&a).unwrap();
    assert_eq!(e.usdc_of(&a.pubkey()) - a0, 1_000 * USDC); // A gets 100% although B paid half
}

// ---- F2: the issuer can turn a failing round into a "success" with money it gets straight back ---- //

#[test]
fn f2_issuer_tops_up_shortfall_closes_and_withdraws_everything() {
    let mut e = Env::new();
    let a = e.investor(100 * PRICE, SG);
    let shill = e.investor(400 * PRICE, HK); // any admitted wallet the issuer controls
    let round = e.open_offering(500 * PRICE, 24).unwrap();
    e.subscribe(&a, round, 100 * PRICE).unwrap(); // real demand: 20% of target
    e.subscribe(&shill, round, 400 * PRICE).unwrap();
    e.close_offering(&shill, round).unwrap(); // before the deadline
    assert_eq!(e.offering(round).status, OfferingStatus::Succeeded);
    e.withdraw_proceeds(500 * PRICE).unwrap(); // issuer has its 400 back + A's 100
    let issuer = e.issuer.insecure_clone();
    assert_eq!(e.usdc_of(&issuer.pubkey()), 500 * PRICE);
    expect_err(e.refund(&a, round, &a.pubkey(), None), "OfferingNotFailed");
}

// ---- sound: failed and successful rounds share one vault but stay separated ---- //

#[test]
fn s1_failed_round_money_survives_a_later_successful_round_and_full_withdrawal() {
    let mut e = Env::new();
    let a = e.investor(100 * PRICE, SG);
    let b = e.investor(100 * PRICE, HK);
    let r1 = e.open_offering(500 * PRICE, 1).unwrap();
    e.subscribe(&a, r1, 100 * PRICE).unwrap();
    // open round: issuer cannot take
    expect_err(e.withdraw_proceeds(1), "ExceedsProceeds");
    // cannot open the next round while r1 is open even after the deadline, until someone closes it
    e.warp_secs(3600); // exactly at the deadline
    e.fund_usdc(&b.pubkey(), 0);
    let stranger = Env::funded(&mut e.svm);
    expect_err(e.close_offering(&stranger, r1), "OfferingStillRunning"); // now == deadline: not past
    e.subscribe(&b, r1, PRICE).unwrap(); // now == deadline: still accepted
    e.warp_secs(1);
    expect_err(e.subscribe(&b, r1, PRICE), "OfferingExpired");
    expect_err(e.open_offering(PRICE, 1).map(|_| ()), "OfferingAlreadyOpen");
    e.close_offering(&stranger, r1).unwrap();
    assert_eq!(e.offering(r1).status, OfferingStatus::Failed);
    expect_err(e.close_offering(&stranger, r1), "OfferingNotOpen");
    // r2 succeeds while r1's refunds are still outstanding
    let r2 = e.open_offering(50 * PRICE, 1).unwrap();
    expect_err(e.subscribe(&b, r1, PRICE), "OfferingNotOpen"); // old round
    e.subscribe(&b, r2, 50 * PRICE).unwrap();
    e.close_offering(&stranger, r2).unwrap();
    expect_err(e.withdraw_proceeds(50 * PRICE + 1), "ExceedsProceeds");
    e.withdraw_proceeds(50 * PRICE).unwrap();
    expect_err(e.withdraw_proceeds(1), "ExceedsProceeds");
    assert_eq!(vault(&e), 101 * PRICE);
    // wrong-round account mixes
    let ix = |e: &Env, off: u32, sub_round: u32, owner: &Pubkey, caller: &Pubkey| {
        Instruction::new_with_bytes(
            e.pid,
            &rail::instruction::Refund {}.data(),
            rail::accounts::Refund {
                caller: *caller,
                config: e.config,
                offering: e.offering_pda(off),
                subscription: e.sub_pda(sub_round, owner),
                usdc_mint: e.usdc,
                owner_usdc: ata(owner, &e.usdc, &spl::ID),
                usdc_vault: pda(&[USDC_VAULT_SEED], &e.pid),
                token_program: spl::ID,
            }
            .to_account_metas(None),
        )
    };
    // r2 (succeeded) subscription presented with the r1 (failed) offering -> seeds mismatch
    let i = ix(&e, r1, r2, &b.pubkey(), &stranger.pubkey());
    let r = e.send(&[i], &[&stranger]);
    println!("refund(failed offering r1, sub of r2): {}", short(&r));
    expect_err(r, "ConstraintSeeds");
    expect_err(e.refund(&stranger, r2, &b.pubkey(), None), "OfferingNotFailed");
    expect_err(e.claim_units(&a, r1), "OfferingNotSucceeded");
    e.refund(&stranger, r1, &a.pubkey(), None).unwrap();
    e.refund(&stranger, r1, &b.pubkey(), None).unwrap();
    expect_err(e.refund(&stranger, r1, &b.pubkey(), None), "AlreadySettled");
    assert_eq!((vault(&e), e.usdc_of(&a.pubkey()), e.usdc_of(&b.pubkey())), (0, 100 * PRICE, 50 * PRICE));
}

// ---- units vs token balance ---- //

#[test]
fn s2_self_transfer_and_frozen_account_operations() {
    let mut e = Env::new();
    let a = e.investor(500 * PRICE, SG);
    let b = e.investor(0, HK);
    e.funded_round(&[(&a, 500)]);
    let a_ata = ata(&a.pubkey(), &e.shares, &t22::ID);
    let b_ata = ata(&b.pubkey(), &e.shares, &t22::ID);
    for n in [1u64, 500] {
        let r = e.transfer_units(&a, &a.pubkey(), n);
        println!("self-transfer {n}: {}", short(&r));
        assert!(r.is_err());
    }
    let c = e.config();
    assert_eq!((e.inv(&a.pubkey()).units, e.shares_of(&a.pubkey()), c.holder_count, c.issued_units), (500, 500, 1, 500));

    let approve = t22::instruction::approve(&t22::ID, &a_ata, &b.pubkey(), &a.pubkey(), &[], 10).unwrap();
    let r = e.send(&[approve], &[&a]);
    println!("approve on frozen: {}", short(&r));
    assert!(r.is_err());
    let close = t22::instruction::close_account(&t22::ID, &a_ata, &a.pubkey(), &a.pubkey(), &[]).unwrap();
    let r = e.send(&[close], &[&a]);
    println!("close with balance: {}", short(&r));
    assert!(r.is_err());
    for kind in [t22::instruction::AuthorityType::AccountOwner, t22::instruction::AuthorityType::CloseAccount] {
        let sa = t22::instruction::set_authority(&t22::ID, &a_ata, Some(&b.pubkey()), kind.clone(), &a.pubkey(), &[]).unwrap();
        let r = e.send(&[sa], &[&a]);
        println!("set_authority {:?} on frozen: {}", kind, short(&r));
    }
    // owner tries to thaw / mint themselves
    let thaw = t22::instruction::thaw_account(&t22::ID, &a_ata, &e.shares, &a.pubkey(), &[]).unwrap();
    assert!(e.send(&[thaw], &[&a]).is_err());
    let mint = t22::instruction::mint_to(&t22::ID, &e.shares, &a_ata, &a.pubkey(), &[], 1).unwrap();
    assert!(e.send(&[mint], &[&a]).is_err());

    // a side (non-ATA) token account cannot be used as source or destination
    let side = Keypair::new();
    let space = 165 + 1 + 4; // base + account type + immutable-owner not needed; allocate generously below
    let _ = space;
    let rent = e.svm.minimum_balance_for_rent_exemption(200);
    let mk = [
        anchor_lang::solana_program::system_instruction::create_account(&a.pubkey(), &side.pubkey(), rent, 165, &t22::ID),
        t22::instruction::initialize_account3(&t22::ID, &side.pubkey(), &e.shares, &a.pubkey()).unwrap(),
    ];
    let r = e.send(&mk, &[&a, &side]);
    println!("create side account: {}", short(&r));
    if r.is_ok() {
        assert_eq!(e.token_state(&side.pubkey()), 2, "side account is frozen by default");
        let ix = Instruction::new_with_bytes(
            e.pid,
            &rail::instruction::TransferUnits { units: 1 }.data(),
            rail::accounts::TransferUnits {
                owner: a.pubkey(),
                config: e.config,
                from_investor: e.investor_pda(&a.pubkey()),
                to_investor: e.investor_pda(&b.pubkey()),
                share_mint: e.shares,
                from_shares: a_ata,
                to_shares: side.pubkey(),
                token_2022_program: t22::ID,
            }
            .to_account_metas(None),
        );
        let r = e.send(&[ix], &[&a]);
        println!("transfer_units to a non-ATA account: {}", short(&r));
        assert!(r.is_err());
    }

    // B (0 units) closes the empty frozen ATA; a later transfer to B fails until it is recreated; no divergence
    let close_b = t22::instruction::close_account(&t22::ID, &b_ata, &b.pubkey(), &b.pubkey(), &[]).unwrap();
    let r = e.send(&[close_b], &[&b]);
    println!("close empty frozen ATA: {}", short(&r));
    if r.is_ok() {
        let r = e.transfer_units(&a, &b.pubkey(), 10);
        println!("transfer to closed ATA: {}", short(&r));
        assert!(r.is_err());
        assert_eq!(e.inv(&b.pubkey()).units, 0);
        let shares = e.shares;
        e.send(&[create_ata(&a.pubkey(), &b.pubkey(), &shares, &t22::ID)], &[&a]).unwrap();
    }
    e.transfer_units(&a, &b.pubkey(), 10).unwrap();
    assert_eq!((e.inv(&b.pubkey()).units, e.shares_of(&b.pubkey()), e.token_state(&b_ata), e.token_state(&a_ata)), (10, 10, 2, 2));
    expect_err(e.transfer_units(&a, &b.pubkey(), 0), "BadAmount");
    expect_err(e.transfer_units(&a, &b.pubkey(), 491), "InsufficientUnits");
}

// ---- holder_count ---- //

#[test]
fn s3_holder_count_through_joins_leaves_reentry_and_revocation() {
    let mut e = Env::new();
    let a = e.investor(300 * PRICE, SG);
    let b = e.investor(0, HK);
    let c = e.investor(0, SG);
    e.funded_round(&[(&a, 300)]);
    assert_eq!(e.config().holder_count, 1);
    e.transfer_units(&a, &b.pubkey(), 300).unwrap(); // full balance to a new holder: 1
    assert_eq!(e.config().holder_count, 1);
    e.transfer_units(&b, &a.pubkey(), 100).unwrap(); // A re-enters: 2
    assert_eq!(e.config().holder_count, 2);
    e.transfer_units(&b, &c.pubkey(), 200).unwrap(); // B leaves, C joins: 2
    assert_eq!(e.config().holder_count, 2);
    e.revoke(&c.pubkey());
    e.transfer_units(&c, &a.pubkey(), 200).unwrap(); // revoked C sells out to existing A: 1
    assert_eq!(e.config().holder_count, 1);
    // revoked C re-approved under another jurisdiction keeps a clean record
    e.approve(&c.pubkey(), HK).unwrap();
    e.approve(&c.pubkey(), SG).unwrap();
    let ic = e.inv(&c.pubkey());
    assert_eq!((ic.units, ic.eligible, ic.jurisdiction), (0, true, SG));
    // approving a holder again does not reset units / pending
    e.approve(&a.pubkey(), HK).unwrap();
    assert_eq!(e.inv(&a.pubkey()).units, 300);
    // second round claim by an existing holder does not double count
    e.fund_usdc(&a.pubkey(), 10 * PRICE);
    e.funded_round(&[(&a, 10)]);
    let cf = e.config();
    assert_eq!((cf.holder_count, cf.issued_units, e.shares_of(&a.pubkey())), (1, 310, 310));
}

// ---- eligibility edge: design says a revoked wallet can no longer "receive" ---- //

#[test]
fn i1_revoked_holder_still_claims_distributions_and_blocklist_is_only_three_codes() {
    let mut e = Env::new();
    let a = e.investor(100 * PRICE, SG);
    e.funded_round(&[(&a, 100)]);
    let lease = e.add_asset("lease", AssetKind::FixedIncome);
    e.revoke(&a.pubkey());
    e.distribute(lease, 1, 100 * USDC).unwrap();
    let a0 = e.usdc_of(&a.pubkey());
    e.claim_distribution(&a).unwrap();
    assert_eq!(e.usdc_of(&a.pubkey()) - a0, 100 * USDC);
    // verifier can re-label a blocked resident with any other code, including nonsense
    let kr = e.wallet(0);
    expect_err(e.approve(&kr.pubkey(), KR), "BlockedJurisdiction");
    e.approve(&kr.pubkey(), 0).unwrap();
    e.approve(&kr.pubkey(), 65535).unwrap();
}

// ---- reports ---- //

#[test]
fn s4_report_substitution_and_f3_kind_relabel_bypass() {
    let mut e = Env::new();
    let a = e.investor(100 * PRICE, SG);
    e.funded_round(&[(&a, 100)]);
    let lease = e.add_asset("lease", AssetKind::FixedIncome);
    let solar = e.add_asset("solar", AssetKind::PerformanceLinked);
    let solar2 = e.add_asset("solar2", AssetKind::PerformanceLinked);
    let reporter = e.reporter.insecure_clone();
    e.submit_report_as(&reporter, solar, 1, [1u8; 32]).unwrap();
    e.submit_report_as(&reporter, lease, 2, [2u8; 32]).unwrap();
    assert!(e.submit_report_as(&reporter, 99, 1, [3u8; 32]).is_err(), "report for a non-existent asset");
    let issuer = e.issuer.insecure_clone();
    let src = e.fund_usdc(&issuer.pubkey(), 10_000 * USDC);
    let dep = |e: &Env, asset_id: u32, period: u32, asset_acct: Pubkey, report: Option<Pubkey>| {
        Instruction::new_with_bytes(
            e.pid,
            &rail::instruction::DepositDistribution { asset_id, period, amount: USDC }.data(),
            rail::accounts::DepositDistribution {
                issuer: e.issuer.pubkey(),
                config: e.config,
                asset: asset_acct,
                report,
                usdc_mint: e.usdc,
                issuer_usdc: src,
                dist_vault: pda(&[DIST_VAULT_SEED], &e.pid),
                token_program: spl::ID,
            }
            .to_account_metas(None),
        )
    };
    let asset = |e: &Env, id: u32| pda(&[ASSET_SEED, &id.to_le_bytes()], &e.pid);
    let cases: Vec<(&str, Instruction)> = vec![
        ("solar p2 with no report", dep(&e, solar, 2, asset(&e, solar), None)),
        ("solar p2 with solar p1 report", dep(&e, solar, 2, asset(&e, solar), Some(e.report_pda(solar, 1)))),
        ("solar p2 with lease p2 report", dep(&e, solar, 2, asset(&e, solar), Some(e.report_pda(lease, 2)))),
        ("solar2 p1 with solar p1 report", dep(&e, solar2, 1, asset(&e, solar2), Some(e.report_pda(solar, 1)))),
        ("solar p2 with an Asset account as report", dep(&e, solar, 2, asset(&e, solar), Some(asset(&e, solar)))),
        ("solar p2 with uninitialised report PDA", dep(&e, solar, 2, asset(&e, solar), Some(e.report_pda(solar, 2)))),
        ("solar p2 with config as report", dep(&e, solar, 2, asset(&e, solar), Some(e.config))),
        ("asset_id=solar but lease asset account", dep(&e, solar, 2, asset(&e, lease), None)),
    ];
    for (name, ix) in cases {
        let r = e.send(&[ix], &[&issuer]);
        println!("{name}: {}", short(&r));
        assert!(r.is_err(), "{name}");
    }
    assert_eq!(dvault(&e), 0);
    // the legitimate one, and the same report reused for a second deposit of the same period
    let ok = dep(&e, solar, 1, asset(&e, solar), Some(e.report_pda(solar, 1)));
    e.send(&[ok.clone()], &[&issuer]).unwrap();
    e.send(&[ok], &[&issuer]).unwrap();
    // F3: unreported performance money is simply booked under the fixed-income asset id
    let relabel = dep(&e, lease, 999, asset(&e, lease), None);
    e.send(&[relabel], &[&issuer]).unwrap();
    assert_eq!(dvault(&e), 3 * USDC);
}

// ---- accumulator solvency ---- //

#[test]
fn s5_dist_vault_stays_solvent_under_rounding_and_transfers() {
    let mut e = Env::new();
    let ks = [e.investor(7 * PRICE, SG), e.investor(11 * PRICE, HK), e.investor(13 * PRICE, SG)];
    e.funded_round(&[(&ks[0], 7), (&ks[1], 11), (&ks[2], 13)]);
    let lease = e.add_asset("lease", AssetKind::FixedIncome);
    let before: Vec<u64> = ks.iter().map(|k| e.usdc_of(&k.pubkey())).collect();
    let mut seed: u64 = 0x9E3779B97F4A7C15;
    let mut rnd = |m: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % m
    };
    let mut deposited = 0u64;
    for i in 0..60u32 {
        let amt = 1 + rnd(997);
        e.distribute(lease, i, amt).unwrap();
        deposited += amt;
        let (f, t) = (rnd(3) as usize, rnd(3) as usize);
        let have = e.inv(&ks[f].pubkey()).units;
        if f != t && have > 0 {
            let n = 1 + rnd(have);
            let (kf, kt) = (ks[f].insecure_clone(), ks[t].pubkey());
            e.transfer_units(&kf, &kt, n).unwrap();
        }
        if rnd(4) == 0 {
            let k = ks[rnd(3) as usize].insecure_clone();
            let r = e.claim_distribution(&k);
            assert!(r.is_ok() || r.as_ref().unwrap_err().contains("NothingToClaim"), "{}", short(&r));
        }
    }
    for k in ks.iter() {
        let k = k.insecure_clone();
        let r = e.claim_distribution(&k);
        assert!(r.is_ok() || r.as_ref().unwrap_err().contains("NothingToClaim"), "{}", short(&r));
    }
    let paid: u64 = ks.iter().zip(&before).map(|(k, b)| e.usdc_of(&k.pubkey()) - b).sum();
    let units: u64 = ks.iter().map(|k| e.inv(&k.pubkey()).units).sum();
    let tokens: u64 = ks.iter().map(|k| e.shares_of(&k.pubkey())).sum();
    println!("deposited {deposited}, paid {paid}, dust left in dist_vault {}", dvault(&e));
    assert_eq!((units, tokens, e.config().issued_units), (31, 31, 31));
    assert!(paid <= deposited);
    assert_eq!(dvault(&e), deposited - paid);
    // dust has no exit: nobody can sweep it
}

// ---- setup ---- //

#[test]
fn s6_prefunded_pdas_do_not_block_initialize_and_decimals_are_checked() {
    let (mut e, r) = boot(true, 6, false);
    println!("initialize with pre-funded config/mint/vaults: {}", short(&r));
    r.unwrap();
    // the rail works afterwards
    let a = e.investor(10 * PRICE, SG);
    e.funded_round(&[(&a, 10)]);
    assert_eq!(e.shares_of(&a.pubkey()), 10);
    let m = e.svm.get_account(&e.shares).unwrap();
    assert_eq!(m.owner, t22::ID);
    println!("share mint data len {}, lamports {}", m.data.len(), m.lamports);

    let (_, r) = boot(false, 9, false);
    println!("initialize with a 9-decimal 'USDC': {}", short(&r));
    assert!(r.is_err());
}

#[test]
fn i2_one_key_may_hold_all_four_roles() {
    let (mut e, r) = boot(false, 6, true);
    r.unwrap();
    let c = e.config();
    assert!(c.issuer == c.verifier && c.issuer == c.custodian && c.issuer == c.reporter);
    // the issuer admits its own wallet, attests its own cap, files its own report
    let issuer = e.issuer.insecure_clone();
    let w = e.investor(10 * PRICE, SG);
    e.funded_round(&[(&w, 10)]);
    let solar = e.add_asset("solar", AssetKind::PerformanceLinked);
    e.submit_report_as(&issuer, solar, 1, [9u8; 32]).unwrap();
    e.distribute(solar, 1, USDC).unwrap();
}

// ---- claim on someone else's subscription / wrong round ---- //

#[test]
fn s7_claim_account_substitution() {
    let mut e = Env::new();
    let a = e.investor(100 * PRICE, SG);
    let b = e.investor(100 * PRICE, HK);
    let round = e.open_offering(100 * PRICE, 24).unwrap();
    e.subscribe(&a, round, 100 * PRICE).unwrap();
    let issuer = e.issuer.insecure_clone();
    e.close_offering(&issuer, round).unwrap();
    e.attest(1000).unwrap();
    let mk = |e: &Env, signer: &Pubkey, inv: &Pubkey, sub: &Pubkey, shares_of: &Pubkey| {
        Instruction::new_with_bytes(
            e.pid,
            &rail::instruction::ClaimUnits {}.data(),
            rail::accounts::ClaimUnits {
                owner: *signer,
                config: e.config,
                investor: e.investor_pda(inv),
                offering: e.offering_pda(round),
                subscription: e.sub_pda(round, sub),
                share_mint: e.shares,
                owner_shares: ata(shares_of, &e.shares, &t22::ID),
                token_2022_program: t22::ID,
            }
            .to_account_metas(None),
        )
    };
    let (ap, bp) = (a.pubkey(), b.pubkey());
    for (name, ix) in [
        ("B claims A's subscription", mk(&e, &bp, &bp, &ap, &bp)),
        ("B claims with A's investor record", mk(&e, &bp, &ap, &ap, &bp)),
        ("A claims into B's share account", mk(&e, &ap, &ap, &ap, &bp)),
    ] {
        let signer = if name.starts_with('B') { b.insecure_clone() } else { a.insecure_clone() };
        let r = e.send(&[ix], &[&signer]);
        println!("{name}: {}", short(&r));
        assert!(r.is_err(), "{name}");
    }
    e.claim_units(&a, round).unwrap();
    expect_err(e.claim_units(&a, round), "AlreadySettled");
    // claim_distribution into someone else's USDC account
    let lease = e.add_asset("lease", AssetKind::FixedIncome);
    e.distribute(lease, 1, USDC).unwrap();
    let ix = Instruction::new_with_bytes(
        e.pid,
        &rail::instruction::ClaimDistribution {}.data(),
        rail::accounts::ClaimDistribution {
            owner: bp,
            config: e.config,
            investor: e.investor_pda(&ap),
            usdc_mint: e.usdc,
            owner_usdc: ata(&bp, &e.usdc, &spl::ID),
            dist_vault: pda(&[DIST_VAULT_SEED], &e.pid),
            token_program: spl::ID,
        }
        .to_account_metas(None),
    );
    let r = e.send(&[ix], &[&b]);
    println!("B claims A's distribution: {}", short(&r));
    assert!(r.is_err());
    // withdraw_proceeds by a non-issuer, and vault substitution
    let ix = Instruction::new_with_bytes(
        e.pid,
        &rail::instruction::WithdrawProceeds { amount: PRICE }.data(),
        rail::accounts::WithdrawProceeds { issuer: bp, config: e.config, usdc_mint: e.usdc, usdc_vault: pda(&[USDC_VAULT_SEED], &e.pid), to: ata(&bp, &e.usdc, &spl::ID), token_program: spl::ID }.to_account_metas(None),
    );
    expect_err(e.send(&[ix], &[&b]), "NotIssuer");
    let ix = Instruction::new_with_bytes(
        e.pid,
        &rail::instruction::WithdrawProceeds { amount: USDC }.data(),
        rail::accounts::WithdrawProceeds { issuer: issuer.pubkey(), config: e.config, usdc_mint: e.usdc, usdc_vault: pda(&[DIST_VAULT_SEED], &e.pid), to: ata(&bp, &e.usdc, &spl::ID), token_program: spl::ID }.to_account_metas(None),
    );
    let r = e.send(&[ix], &[&issuer]);
    println!("issuer withdraws 'proceeds' from dist_vault: {}", short(&r));
    assert!(r.is_err());
    assert_eq!(dvault(&e), USDC);
}

// ---- F4: a holder fills the holder slots with unsolicited 1-unit transfers; later subscribers cannot claim ---- //

#[test]
fn f4_holder_slot_griefing_blocks_claims_of_a_successful_round() {
    let mut e = Env::new();
    let griefer = e.investor(10 * PRICE, SG);
    e.funded_round(&[(&griefer, 10)]);
    let victim = e.investor(100 * PRICE, HK);
    let round = e.open_offering(100 * PRICE, 24).unwrap();
    e.subscribe(&victim, round, 100 * PRICE).unwrap();
    let issuer = e.issuer.insecure_clone();
    e.close_offering(&issuer, round).unwrap();
    e.attest(110).unwrap();
    // two admitted wallets that never asked for units (recipient does not sign)
    let p1 = e.investor(0, SG);
    let p2 = e.investor(0, SG);
    e.transfer_units(&griefer, &p1.pubkey(), 1).unwrap();
    e.transfer_units(&griefer, &p2.pubkey(), 1).unwrap();
    assert_eq!(e.config().holder_count, MAX_HOLDERS);
    expect_err(e.claim_units(&victim, round), "TooManyHolders");
    e.withdraw_proceeds(110 * PRICE).unwrap();
    assert_eq!((vault(&e), e.usdc_of(&victim.pubkey()), e.shares_of(&victim.pubkey())), (0, 0, 0));
}

// ---- F5: no upper bound on the deadline: an unreachable round locks subscriptions indefinitely ---- //

#[test]
fn f5_far_future_deadline_locks_subscriptions() {
    let mut e = Env::new();
    let a = e.investor(100 * PRICE, SG);
    let round = e.open_offering(500 * PRICE, 24 * 365 * 1000).unwrap(); // 1000 years
    e.subscribe(&a, round, 100 * PRICE).unwrap();
    e.warp_secs(10 * 365 * 24 * 3600);
    expect_err(e.close_offering(&a, round), "OfferingStillRunning");
    expect_err(e.refund(&a, round, &a.pubkey(), None), "OfferingNotFailed");
    expect_err(e.open_offering(PRICE, 1).map(|_| ()), "OfferingAlreadyOpen"); // and the rail itself is stuck on this round
}
