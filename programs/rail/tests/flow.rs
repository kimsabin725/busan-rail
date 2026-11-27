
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
const PRICE: u64 = 1_000 * USDC;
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
        let tx = match VersionedTransaction::try_new(VersionedMessage::Legacy(msg), signers) {
            Ok(tx) => tx,
            Err(err) => return Err(format!("MissingSignature {err:?}")),
        };
        let r = self.svm.send_transaction(tx).map(|_| ()).map_err(|e| format!("{:?} {}", e.err, e.meta.logs.join("\n")));
        self.svm.expire_blockhash();
        r
    }

    fn funded(svm: &mut LiteSVM) -> Keypair {
        let k = Keypair::new();
        svm.airdrop(&k.pubkey(), 100_000_000_000).unwrap();
        k
    }

    fn bare() -> Self {
        let pid = rail::id();
        let mut svm = LiteSVM::new();
        svm.add_program(pid, include_bytes!(concat!(env!("CARGO_TARGET_TMPDIR"), "/../deploy/rail.so"))).unwrap();
        let issuer = Self::funded(&mut svm);
        let verifier = Self::funded(&mut svm);
        let custodian = Self::funded(&mut svm);
        let reporter = Self::funded(&mut svm);
        let pd = programdata(&pid);
        let mut acct = svm.get_account(&pd).unwrap();
        acct.data[12] = 1;
        acct.data[13..45].copy_from_slice(issuer.pubkey().as_ref());
        svm.set_account(pd, acct).unwrap();
        let mut e = Env { svm, pid, issuer, verifier, custodian, reporter, usdc: Pubkey::default(), config: pda(&[CONFIG_SEED], &pid), shares: pda(&[SHARE_MINT_SEED], &pid) };
        e.usdc = e.classic_mint(6);
        e
    }

    fn new() -> Self {
        let mut e = Self::bare();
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

    fn revoke_as(&mut self, signer: &Keypair, w: &Pubkey) -> Result<(), String> {
        let ix = Instruction::new_with_bytes(
            self.pid,
            &rail::instruction::RevokeInvestor {}.data(),
            rail::accounts::RevokeInvestor { verifier: signer.pubkey(), config: self.config, investor: self.investor_pda(w) }.to_account_metas(None),
        );
        self.send(&[ix], &[signer])
    }

    fn revoke(&mut self, w: &Pubkey) {
        let v = self.verifier.insecure_clone();
        self.revoke_as(&v, w).unwrap();
    }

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

    fn open_offering_as(&mut self, signer: &Keypair, target: u64, hours: i64) -> Result<u32, String> {
        let round = self.config().current_round + 1;
        let ix = Instruction::new_with_bytes(
            self.pid,
            &rail::instruction::OpenOffering { target, deadline: self.now() + hours * 3600 }.data(),
            rail::accounts::OpenOffering { issuer: signer.pubkey(), config: self.config, offering: self.offering_pda(round), system_program: system_program::ID }.to_account_metas(None),
        );
        self.send(&[ix], &[signer]).map(|_| round)
    }

    fn open_offering(&mut self, target: u64, hours: i64) -> Result<u32, String> {
        let issuer = self.issuer.insecure_clone();
        self.open_offering_as(&issuer, target, hours)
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
                investor: self.investor_pda(owner),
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

    fn transfer_ix(&self, from: &Pubkey, to: &Pubkey, units: u64) -> Instruction {
        Instruction::new_with_bytes(
            self.pid,
            &rail::instruction::TransferUnits { units }.data(),
            rail::accounts::TransferUnits {
                owner: *from,
                config: self.config,
                from_investor: self.investor_pda(from),
                to_owner: *to,
                to_investor: self.investor_pda(to),
                share_mint: self.shares,
                from_shares: ata(from, &self.shares, &t22::ID),
                to_shares: ata(to, &self.shares, &t22::ID),
                from_pledge: self.pledge_pda(from),
                from_lending: self.lending_pda(from),
                token_2022_program: t22::ID,
            }
            .to_account_metas(None),
        )
    }

    fn pledge_pda(&self, w: &Pubkey) -> Pubkey {
        pda(&[PLEDGE_SEED, w.as_ref()], &self.pid)
    }

    fn lending_pda(&self, w: &Pubkey) -> Pubkey {
        pda(&[LENDING_SEED, w.as_ref()], &self.pid)
    }

    fn repay(&mut self, owner: &Keypair, lender: &Pubkey) -> Result<(), String> {
        let ix = Instruction::new_with_bytes(
            self.pid,
            &rail::instruction::RepayPledge {}.data(),
            rail::accounts::RepayPledge {
                owner: owner.pubkey(),
                config: self.config,
                pledge: self.pledge_pda(&owner.pubkey()),
                usdc_mint: self.usdc,
                owner_usdc: ata(&owner.pubkey(), &self.usdc, &spl::ID),
                lender_usdc: ata(lender, &self.usdc, &spl::ID),
                lending: self.lending_pda(&self.pledge_lender(&owner.pubkey())),
                token_program: spl::ID,
            }
            .to_account_metas(None),
        );
        self.send(&[ix], &[owner])
    }

    fn pledge(&mut self, owner: &Keypair, lender: &Keypair, units: u64, due: i64) -> Result<(), String> {
        self.pledge_for(owner, lender, units, due, USDC, USDC)
    }

    fn pledge_for(&mut self, owner: &Keypair, lender: &Keypair, units: u64, due: i64, lent: u64, repay: u64) -> Result<(), String> {
        let ix = Instruction::new_with_bytes(
            self.pid,
            &rail::instruction::PledgeUnits { units, due, lent, repay }.data(),
            rail::accounts::PledgeUnits {
                owner: owner.pubkey(),
                config: self.config,
                investor: self.investor_pda(&owner.pubkey()),
                lender: lender.pubkey(),
                lender_investor: self.investor_pda(&lender.pubkey()),
                pledge: self.pledge_pda(&owner.pubkey()),
                lending: self.lending_pda(&lender.pubkey()),
                lender_pledge: self.pledge_pda(&lender.pubkey()),
                owner_lending: self.lending_pda(&owner.pubkey()),
                share_mint: self.shares,
                owner_shares: ata(&owner.pubkey(), &self.shares, &t22::ID),
                usdc_mint: self.usdc,
                lender_usdc: ata(&lender.pubkey(), &self.usdc, &spl::ID),
                owner_usdc: ata(&owner.pubkey(), &self.usdc, &spl::ID),
                token_program: spl::ID,
                token_2022_program: t22::ID,
                system_program: system_program::ID,
            }
            .to_account_metas(None),
        );
        if owner.pubkey() == lender.pubkey() {
            self.send(&[ix], &[owner])
        } else {
            self.send(&[ix], &[owner, lender])
        }
    }

    fn release(&mut self, lender: &Keypair, owner: &Pubkey) -> Result<(), String> {
        let ix = Instruction::new_with_bytes(
            self.pid,
            &rail::instruction::ReleasePledge {}.data(),
            rail::accounts::ReleasePledge { caller: lender.pubkey(), pledge: self.pledge_pda(owner), owner: *owner, lending: self.lending_pda(&self.pledge_lender(owner)) }.to_account_metas(None),
        );
        self.send(&[ix], &[lender])
    }

    fn foreclose(&mut self, lender: &Keypair, owner: &Pubkey) -> Result<(), String> {
        let ix = Instruction::new_with_bytes(
            self.pid,
            &rail::instruction::ForeclosePledge {}.data(),
            rail::accounts::ForeclosePledge {
                lender: lender.pubkey(),
                config: self.config,
                pledge: self.pledge_pda(owner),
                owner: *owner,
                from_investor: self.investor_pda(owner),
                to_investor: self.investor_pda(&lender.pubkey()),
                share_mint: self.shares,
                from_shares: ata(owner, &self.shares, &t22::ID),
                to_shares: ata(&lender.pubkey(), &self.shares, &t22::ID),
                lending: self.lending_pda(&self.pledge_lender(owner)),
                token_2022_program: t22::ID,
            }
            .to_account_metas(None),
        );
        self.send(&[ix], &[lender])
    }

    fn transfer_without_receiver_signature(&mut self, from: &Keypair, to: &Pubkey, units: u64) -> Result<(), String> {
        let mut ix = self.transfer_ix(&from.pubkey(), to, units);
        for meta in ix.accounts.iter_mut().filter(|m| m.pubkey == *to) {
            meta.is_signer = false;
        }
        self.send(&[ix], &[from])
    }

    fn transfer_units(&mut self, from: &Keypair, to: &Keypair, units: u64) -> Result<(), String> {
        let ix = self.transfer_ix(&from.pubkey(), &to.pubkey(), units);
        if from.pubkey() == to.pubkey() {
            self.send(&[ix], &[from])
        } else {
            self.send(&[ix], &[from, to])
        }
    }

    fn add_asset_as(&mut self, signer: &Keypair, name: &str, kind: AssetKind) -> Result<u32, String> {
        let id = self.config().asset_count + 1;
        let ix = Instruction::new_with_bytes(
            self.pid,
            &rail::instruction::AddAsset { name: name.into(), kind }.data(),
            rail::accounts::AddAsset { issuer: signer.pubkey(), config: self.config, asset: pda(&[ASSET_SEED, &id.to_le_bytes()], &self.pid), system_program: system_program::ID }.to_account_metas(None),
        );
        self.send(&[ix], &[signer]).map(|_| id)
    }

    fn add_asset(&mut self, name: &str, kind: AssetKind) -> u32 {
        let issuer = self.issuer.insecure_clone();
        self.add_asset_as(&issuer, name, kind).unwrap()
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
        self.distribute_as(&issuer, asset_id, period, amount)
    }

    fn distribute_as(&mut self, signer: &Keypair, asset_id: u32, period: u32, amount: u64) -> Result<(), String> {
        let src = self.fund_usdc(&signer.pubkey(), amount);
        let report = self.report_pda(asset_id, period);
        let ix = Instruction::new_with_bytes(
            self.pid,
            &rail::instruction::DepositDistribution { asset_id, period, amount }.data(),
            rail::accounts::DepositDistribution {
                issuer: signer.pubkey(),
                config: self.config,
                asset: pda(&[ASSET_SEED, &asset_id.to_le_bytes()], &self.pid),
                report: self.svm.get_account(&report).map(|_| report),
                usdc_mint: self.usdc,
                issuer_usdc: src,
                record: pda(&[DISTRIBUTION_SEED, &asset_id.to_le_bytes(), &period.to_le_bytes()], &self.pid),
                dist_vault: pda(&[DIST_VAULT_SEED], &self.pid),
                token_program: spl::ID,
                system_program: system_program::ID,
            }
            .to_account_metas(None),
        );
        self.send(&[ix], &[signer])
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

    fn withdraw_proceeds_as(&mut self, signer: &Keypair, amount: u64) -> Result<(), String> {
        let to = self.fund_usdc(&signer.pubkey(), 0);
        let ix = Instruction::new_with_bytes(
            self.pid,
            &rail::instruction::WithdrawProceeds { amount }.data(),
            rail::accounts::WithdrawProceeds { issuer: signer.pubkey(), config: self.config, usdc_mint: self.usdc, usdc_vault: pda(&[USDC_VAULT_SEED], &self.pid), to, token_program: spl::ID }.to_account_metas(None),
        );
        self.send(&[ix], &[signer])
    }

    fn withdraw_proceeds(&mut self, amount: u64) -> Result<(), String> {
        let issuer = self.issuer.insecure_clone();
        self.withdraw_proceeds_as(&issuer, amount)
    }

    fn pledge_lender(&self, owner: &Pubkey) -> Pubkey {
        self.svm.get_account(&self.pledge_pda(owner)).map(|a| Pledge::try_deserialize(&mut &a.data[..]).unwrap().lender).unwrap_or_default()
    }

    fn open_loans(&self, lender: &Pubkey) -> u32 {
        self.svm.get_account(&self.lending_pda(lender)).map(|a| Lending::try_deserialize(&mut &a.data[..]).unwrap().open).unwrap_or(0)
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

#[test]
fn scene1_only_admitted_offshore_wallets_get_in() {
    let mut e = Env::new();
    let sg = e.wallet(10 * PRICE);
    let kr = e.wallet(10 * PRICE);
    expect_err(e.approve(&kr.pubkey(), KR), "BlockedJurisdiction");
    expect_err(e.approve(&kr.pubkey(), 156), "BlockedJurisdiction");
    expect_err(e.approve(&kr.pubkey(), 840), "BlockedJurisdiction");
    let issuer = e.issuer.insecure_clone();
    expect_err(e.approve_as(&issuer, &sg.pubkey(), SG), "NotVerifier");
    e.approve(&sg.pubkey(), SG).unwrap();
    assert!(e.inv(&sg.pubkey()).eligible);
    let round = e.open_offering(10 * PRICE, 24).unwrap();
    expect_err(e.subscribe(&kr, round, PRICE), "AccountNotInitialized");
    e.subscribe(&sg, round, PRICE).unwrap();
    e.revoke(&sg.pubkey());
    expect_err(e.subscribe(&sg, round, PRICE), "NotEligible");
}

#[test]
fn scene2_missed_target_anyone_sends_the_money_back() {
    let mut e = Env::new();
    let a = e.investor(100 * PRICE, SG);
    let b = e.investor(100 * PRICE, HK);
    let round = e.open_offering(500 * PRICE, 24).unwrap();
    e.subscribe(&a, round, 100 * PRICE).unwrap();
    e.subscribe(&b, round, 50 * PRICE).unwrap();
    let stranger = Env::funded(&mut e.svm);
    expect_err(e.close_offering(&stranger, round), "OfferingStillRunning");
    expect_err(e.refund(&stranger, round, &a.pubkey(), None), "OfferingNotFailed");
    expect_err(e.withdraw_proceeds(1), "ExceedsProceeds");
    e.warp_secs(25 * 3600);
    expect_err(e.subscribe(&a, round, PRICE), "OfferingExpired");
    e.close_offering(&stranger, round).unwrap();
    assert_eq!(e.offering(round).status, OfferingStatus::Failed);
    expect_err(e.withdraw_proceeds(1), "ExceedsProceeds");
    e.attest(1_000).unwrap();
    expect_err(e.claim_units(&a, round), "OfferingNotSucceeded");
    let theirs = e.fund_usdc(&stranger.pubkey(), 0);
    expect_err(e.refund(&stranger, round, &a.pubkey(), Some(theirs)), "ConstraintTokenOwner");
    e.refund(&stranger, round, &a.pubkey(), None).unwrap();
    e.refund(&stranger, round, &b.pubkey(), None).unwrap();
    assert_eq!(e.usdc_of(&a.pubkey()), 100 * PRICE);
    assert_eq!(e.usdc_of(&b.pubkey()), 100 * PRICE);
    expect_err(e.refund(&stranger, round, &a.pubkey(), None), "AlreadySettled");
    assert_eq!(e.token_amount(&pda(&[USDC_VAULT_SEED], &e.pid)), 0);
}

#[test]
fn scene3_issuance_never_exceeds_what_the_custodian_attested() {
    let mut e = Env::new();
    let a = e.investor(300 * PRICE, SG);
    let b = e.investor(300 * PRICE, HK);
    let round = e.open_offering(500 * PRICE, 24).unwrap();
    e.subscribe(&a, round, 300 * PRICE).unwrap();
    e.subscribe(&b, round, 200 * PRICE).unwrap();
    let issuer = e.issuer.insecure_clone();
    e.close_offering(&issuer, round).unwrap();
    assert_eq!(e.offering(round).status, OfferingStatus::Succeeded);
    expect_err(e.claim_units(&a, round), "CapExceeded");
    expect_err(e.withdraw_proceeds(1), "ExceedsProceeds");
    expect_err(e.attest_as(&issuer, 500), "NotCustodian");
    e.attest(400).unwrap();
    e.claim_units(&a, round).unwrap();
    expect_err(e.claim_units(&b, round), "CapExceeded");
    expect_err(e.withdraw_proceeds(300 * PRICE + 1), "ExceedsProceeds");
    assert_eq!(e.shares_of(&a.pubkey()), 300);
    assert_eq!(e.token_state(&ata(&a.pubkey(), &e.shares, &t22::ID)), 2, "units rest in a frozen account");
    e.attest(500).unwrap();
    e.claim_units(&b, round).unwrap();
    expect_err(e.claim_units(&b, round), "AlreadySettled");
    expect_err(e.attest(499), "CapBelowIssued");
    let c = e.config();
    assert_eq!((c.issued_units, c.cap_units, c.holder_count), (500, 500, 2));
    expect_err(e.withdraw_proceeds(500 * PRICE + 1), "ExceedsProceeds");
    e.withdraw_proceeds(500 * PRICE).unwrap();
    expect_err(e.withdraw_proceeds(1), "ExceedsProceeds");
    assert_eq!(e.usdc_of(&issuer.pubkey()), 500 * PRICE);
}

#[test]
fn scene4_units_move_only_between_admitted_wallets_within_the_limits() {
    let mut e = Env::new();
    let a = e.investor(500 * PRICE, SG);
    let b = e.investor(0, HK);
    e.funded_round(&[(&a, 500)]);
    let raw = t22::instruction::transfer_checked(&t22::ID, &ata(&a.pubkey(), &e.shares, &t22::ID), &e.shares, &ata(&b.pubkey(), &e.shares, &t22::ID), &a.pubkey(), &[], 1, 0).unwrap();
    expect_err(e.send(&[raw], &[&a]), "Custom(17)");
    let burn = t22::instruction::burn_checked(&t22::ID, &ata(&a.pubkey(), &e.shares, &t22::ID), &e.shares, &a.pubkey(), &[], 1, 0).unwrap();
    expect_err(e.send(&[burn], &[&a]), "Custom(17)");
    e.transfer_units(&a, &b, 200).unwrap();
    assert_eq!((e.shares_of(&a.pubkey()), e.shares_of(&b.pubkey())), (300, 200));
    assert_eq!((e.inv(&a.pubkey()).units, e.inv(&b.pubkey()).units), (300, 200));
    assert_eq!(e.token_state(&ata(&a.pubkey(), &e.shares, &t22::ID)), 2);
    assert_eq!(e.token_state(&ata(&b.pubkey(), &e.shares, &t22::ID)), 2);
    assert_eq!(e.config().holder_count, 2);
    let outsider = e.wallet(0);
    expect_err(e.transfer_units(&a, &outsider, 1), "AccountNotInitialized");
    e.revoke(&b.pubkey());
    expect_err(e.transfer_units(&a, &b, 1), "NotEligible");
    e.transfer_units(&b, &a, 200).unwrap();
    assert_eq!(e.config().holder_count, 1);
    let thief = e.investor(0, SG);
    expect_err(e.transfer_units(&thief, &a, 1), "InsufficientUnits");
    expect_err(e.transfer_units(&a, &a, 1), "ConstraintDuplicateMutableAccount");
    expect_err(e.transfer_without_receiver_signature(&a, &thief.pubkey(), 1), "AccountNotSigner");
    let c = e.investor(0, SG);
    let d = e.investor(0, HK);
    let f = e.investor(0, SG);
    e.transfer_units(&a, &c, 100).unwrap();
    e.transfer_units(&a, &d, 100).unwrap();
    assert_eq!(e.config().holder_count, 3);
    expect_err(e.transfer_units(&a, &f, 1), "TooManyHolders");
    e.transfer_units(&d, &f, 100).unwrap();
    assert_eq!(e.config().holder_count, 3);
    let g = e.investor(200 * PRICE, HK);
    expect_err(e.transfer_units(&a, &g, 1), "TooManyHolders");
    let _ = g;
}

#[test]
fn scene4b_per_holder_limit() {
    let mut e = Env::new();
    let a = e.investor(600 * PRICE, SG);
    let b = e.investor(100 * PRICE, HK);
    e.funded_round(&[(&a, 600), (&b, 100)]);
    expect_err(e.transfer_units(&b, &a, 1), "HolderLimitExceeded");
    let round = e.open_offering(PRICE, 24).unwrap();
    e.fund_usdc(&a.pubkey(), PRICE);
    expect_err(e.subscribe(&a, round, PRICE), "HolderLimitExceeded");
    assert_eq!(e.usdc_of(&a.pubkey()), PRICE);
}

#[test]
fn scene5_distributions_follow_units_and_reports() {
    let mut e = Env::new();
    let a = e.investor(300 * PRICE, SG);
    let b = e.investor(100 * PRICE, HK);
    e.funded_round(&[(&a, 300), (&b, 100)]);
    let lease = e.add_asset("Busan pilot equipment lease", AssetKind::FixedIncome);
    let solar = e.add_asset("Busan New Port solar", AssetKind::PerformanceLinked);
    let reporter = e.reporter.insecure_clone();
    let issuer = e.issuer.insecure_clone();
    e.distribute(lease, 202601, 4_000 * USDC).unwrap();
    expect_err(e.distribute(solar, 202601, 400 * USDC), "ReportRequired");
    expect_err(e.submit_report_as(&issuer, solar, 202601, [7u8; 32]), "NotReporter");
    e.submit_report_as(&reporter, solar, 202601, [7u8; 32]).unwrap();
    expect_err(e.submit_report_as(&reporter, solar, 202601, [8u8; 32]), "already in use");
    e.distribute(solar, 202601, 400 * USDC).unwrap();
    let (a0, b0) = (e.usdc_of(&a.pubkey()), e.usdc_of(&b.pubkey()));
    e.claim_distribution(&a).unwrap();
    assert_eq!(e.usdc_of(&a.pubkey()) - a0, 3_300 * USDC);
    expect_err(e.claim_distribution(&a), "NothingToClaim");
    e.transfer_units(&b, &a, 100).unwrap();
    e.distribute(lease, 202602, 4_000 * USDC).unwrap();
    e.claim_distribution(&b).unwrap();
    assert_eq!(e.usdc_of(&b.pubkey()) - b0, 1_100 * USDC);
    let a1 = e.usdc_of(&a.pubkey());
    e.claim_distribution(&a).unwrap();
    assert_eq!(e.usdc_of(&a.pubkey()) - a1, 4_000 * USDC);
    assert_eq!(e.token_amount(&pda(&[DIST_VAULT_SEED], &e.pid)), 0);
}

#[test]
fn scene5b_late_joiner_gets_nothing_from_earlier_periods() {
    let mut e = Env::new();
    let a = e.investor(100 * PRICE, SG);
    let b = e.investor(100 * PRICE, HK);
    e.funded_round(&[(&a, 100)]);
    let lease = e.add_asset("lease", AssetKind::FixedIncome);
    expect_err(
        {
            let mut e2 = Env::new();
            let l = e2.add_asset("lease", AssetKind::FixedIncome);
            e2.distribute(l, 1, USDC)
        },
        "NoUnits",
    );
    e.distribute(lease, 1, 1_000 * USDC).unwrap();
    e.funded_round(&[(&b, 100)]);
    e.distribute(lease, 2, 1_000 * USDC).unwrap();
    let (a0, b0) = (e.usdc_of(&a.pubkey()), e.usdc_of(&b.pubkey()));
    e.claim_distribution(&a).unwrap();
    e.claim_distribution(&b).unwrap();
    assert_eq!(e.usdc_of(&a.pubkey()) - a0, 1_500 * USDC);
    assert_eq!(e.usdc_of(&b.pubkey()) - b0, 500 * USDC);
}

#[test]
fn scene6_a_second_asset_raises_the_cap_and_opens_a_new_round() {
    let mut e = Env::new();
    let a = e.investor(400 * PRICE, SG);
    let b = e.investor(400 * PRICE, HK);
    let r1 = e.funded_round(&[(&a, 200)]);
    assert_eq!(e.config().cap_units, 200);
    let r2 = e.open_offering(300 * PRICE, 24).unwrap();
    expect_err(e.open_offering(PRICE, 24).map(|_| ()), "OfferingAlreadyOpen");
    assert_eq!((r1, r2), (1, 2));
    e.subscribe(&a, r2, 100 * PRICE).unwrap();
    e.subscribe(&b, r2, 200 * PRICE).unwrap();
    let issuer = e.issuer.insecure_clone();
    e.close_offering(&issuer, r2).unwrap();
    e.add_asset("Busan New Port solar", AssetKind::PerformanceLinked);
    expect_err(e.claim_units(&b, r2), "CapExceeded");
    e.attest(500).unwrap();
    e.claim_units(&a, r2).unwrap();
    e.claim_units(&b, r2).unwrap();
    let c = e.config();
    assert_eq!((c.issued_units, c.cap_units, c.holder_count, c.asset_count), (500, 500, 2, 1));
    assert_eq!((e.shares_of(&a.pubkey()), e.shares_of(&b.pubkey())), (300, 200));
}

#[test]
fn only_the_upgrade_authority_initializes_and_only_once() {
    let mut e = Env::new();
    let issuer = e.issuer.insecure_clone();
    expect_err(e.initialize_as(&issuer), "already in use");
    let pid = rail::id();
    let mut svm = LiteSVM::new();
    svm.add_program(pid, include_bytes!(concat!(env!("CARGO_TARGET_TMPDIR"), "/../deploy/rail.so"))).unwrap();
    let real = Env::funded(&mut svm);
    let attacker = Env::funded(&mut svm);
    let pd = programdata(&pid);
    let mut acct = svm.get_account(&pd).unwrap();
    acct.data[12] = 1;
    acct.data[13..45].copy_from_slice(real.pubkey().as_ref());
    svm.set_account(pd, acct).unwrap();
    let mut e = Env { svm, pid, issuer: attacker.insecure_clone(), verifier: Keypair::new(), custodian: Keypair::new(), reporter: Keypair::new(), usdc: Pubkey::default(), config: pda(&[CONFIG_SEED], &pid), shares: pda(&[SHARE_MINT_SEED], &pid) };
    e.usdc = e.classic_mint(6);
    expect_err(e.initialize_as(&attacker), "NotUpgradeAuthority");
}

#[test]
fn bad_inputs_are_refused() {
    let mut e = Env::new();
    let a = e.investor(10 * PRICE, SG);
    expect_err(e.open_offering(PRICE + 1, 24).map(|_| ()), "BadAmount");
    expect_err(e.open_offering(PRICE, -1).map(|_| ()), "BadDeadline");
    let round = e.open_offering(10 * PRICE, 24).unwrap();
    expect_err(e.subscribe(&a, round, 0), "BadAmount");
    expect_err(e.subscribe(&a, round, PRICE / 2), "BadAmount");
}

#[test]
fn audit1_unissued_subscribers_of_a_successful_round_get_their_money_back() {
    let mut e = Env::new();
    let a = e.investor(300 * PRICE, SG);
    let b = e.investor(200 * PRICE, HK);
    let round = e.open_offering(500 * PRICE, 24).unwrap();
    e.subscribe(&a, round, 300 * PRICE).unwrap();
    e.subscribe(&b, round, 200 * PRICE).unwrap();
    let issuer = e.issuer.insecure_clone();
    e.close_offering(&issuer, round).unwrap();
    expect_err(e.withdraw_proceeds(1), "ExceedsProceeds");
    let stranger = Env::funded(&mut e.svm);
    expect_err(e.refund(&stranger, round, &a.pubkey(), None), "RefundNotAllowed");
    e.refund(&a, round, &a.pubkey(), None).unwrap();
    assert_eq!(e.usdc_of(&a.pubkey()), 300 * PRICE);
    expect_err(e.claim_units(&a, round), "AlreadySettled");
    e.attest(500).unwrap();
    e.revoke(&b.pubkey());
    expect_err(e.claim_units(&b, round), "NotEligible");
    e.warp_secs(REFUND_GRACE_SECS + 1);
    let theirs = e.fund_usdc(&stranger.pubkey(), 0);
    expect_err(e.refund(&stranger, round, &b.pubkey(), Some(theirs)), "ConstraintTokenOwner");
    e.refund(&stranger, round, &b.pubkey(), None).unwrap();
    assert_eq!(e.usdc_of(&b.pubkey()), 200 * PRICE);
    assert_eq!(e.token_amount(&pda(&[USDC_VAULT_SEED], &e.pid)), 0);
    assert_eq!(e.config().proceeds_available, 0);
}

#[test]
fn audit2_strangers_cannot_empty_a_successful_round() {
    let mut e = Env::new();
    let a = e.investor(300 * PRICE, SG);
    let b = e.investor(200 * PRICE, HK);
    let round = e.open_offering(500 * PRICE, 24).unwrap();
    e.subscribe(&a, round, 300 * PRICE).unwrap();
    e.subscribe(&b, round, 200 * PRICE).unwrap();
    let issuer = e.issuer.insecure_clone();
    e.close_offering(&issuer, round).unwrap();
    e.warp_secs(REFUND_GRACE_SECS + 1);
    let stranger = Env::funded(&mut e.svm);
    expect_err(e.refund(&stranger, round, &a.pubkey(), None), "RefundNotAllowed");
    e.attest(500).unwrap();
    e.claim_units(&a, round).unwrap();
    e.refund(&b, round, &b.pubkey(), None).unwrap();
    assert_eq!(e.usdc_of(&b.pubkey()), 200 * PRICE);
    e.withdraw_proceeds(300 * PRICE).unwrap();
    expect_err(e.withdraw_proceeds(1), "ExceedsProceeds");
}

#[test]
fn audit1_no_oversubscription_and_self_filling_does_not_pay() {
    let mut e = Env::new();
    let real = e.investor(100 * PRICE, SG);
    let shill = e.investor(500 * PRICE, HK);
    let round = e.open_offering(500 * PRICE, 24).unwrap();
    e.subscribe(&real, round, 100 * PRICE).unwrap();
    expect_err(e.subscribe(&shill, round, 500 * PRICE), "Oversubscribed");
    e.subscribe(&shill, round, 400 * PRICE).unwrap();
    let issuer = e.issuer.insecure_clone();
    e.close_offering(&issuer, round).unwrap();
    expect_err(e.withdraw_proceeds(1), "ExceedsProceeds");
    e.refund(&real, round, &real.pubkey(), None).unwrap();
    assert_eq!(e.usdc_of(&real.pubkey()), 100 * PRICE);
}

#[test]
fn audit1_slots_deadlines_and_single_distribution() {
    let mut e = Env::new();
    let a = e.investor(100 * PRICE, SG);
    let victim = e.investor(100 * PRICE, HK);
    e.funded_round(&[(&a, 100)]);
    let w1 = e.investor(0, SG);
    expect_err(e.transfer_without_receiver_signature(&a, &w1.pubkey(), 1), "AccountNotSigner");
    assert_eq!(e.config().holder_count, 1);
    e.funded_round(&[(&victim, 100)]);
    assert_eq!(e.shares_of(&victim.pubkey()), 100);
    expect_err(e.open_offering(PRICE, 91 * 24).map(|_| ()), "DeadlineTooFar");
    let lease = e.add_asset("lease", AssetKind::FixedIncome);
    e.distribute(lease, 202601, 200 * USDC).unwrap();
    expect_err(e.distribute(lease, 202601, 200 * USDC), "already in use");
    e.distribute(lease, 202602, 200 * USDC).unwrap();
    e.open_offering(PRICE, 90 * 24).unwrap();
}

#[test]
fn audit1_roles_jurisdiction_and_earned_distributions() {
    let mut e = Env::new();
    let w = e.wallet(0);
    expect_err(e.approve(&w.pubkey(), 0), "BadJurisdiction");
    let a = e.investor(100 * PRICE, SG);
    e.funded_round(&[(&a, 100)]);
    let lease = e.add_asset("lease", AssetKind::FixedIncome);
    e.distribute(lease, 1, 100 * USDC).unwrap();
    e.revoke(&a.pubkey());
    let before = e.usdc_of(&a.pubkey());
    e.claim_distribution(&a).unwrap();
    assert_eq!(e.usdc_of(&a.pubkey()) - before, 100 * USDC);
    let pid = rail::id();
    let mut svm = LiteSVM::new();
    svm.add_program(pid, include_bytes!(concat!(env!("CARGO_TARGET_TMPDIR"), "/../deploy/rail.so"))).unwrap();
    let issuer = Env::funded(&mut svm);
    let pd = programdata(&pid);
    let mut acct = svm.get_account(&pd).unwrap();
    acct.data[12] = 1;
    acct.data[13..45].copy_from_slice(issuer.pubkey().as_ref());
    svm.set_account(pd, acct).unwrap();
    let mut e2 = Env { svm, pid, issuer: issuer.insecure_clone(), verifier: Keypair::new(), custodian: Keypair::new(), reporter: Keypair::new(), usdc: Pubkey::default(), config: pda(&[CONFIG_SEED], &pid), shares: pda(&[SHARE_MINT_SEED], &pid) };
    e2.usdc = e2.classic_mint(6);
    let (v, c, r) = (Keypair::new(), Keypair::new(), Keypair::new());
    let cases: [[&Keypair; 3]; 6] = [[&issuer, &c, &r], [&v, &issuer, &r], [&v, &c, &issuer], [&v, &v, &r], [&v, &c, &v], [&v, &c, &c]];
    for [ver, cus, rep] in cases {
        e2.verifier = ver.insecure_clone();
        e2.custodian = cus.insecure_clone();
        e2.reporter = rep.insecure_clone();
        expect_err(e2.initialize_as(&issuer), "RolesMustDiffer");
    }
    e2.verifier = v;
    e2.custodian = c;
    e2.reporter = r;
    e2.initialize_as(&issuer).unwrap();
}

#[test]
fn audit3_refund_rule_edges_and_round_figure() {
    let mut e = Env::new();
    let a = e.investor(300 * PRICE, SG);
    let b = e.investor(200 * PRICE, HK);
    let round = e.open_offering(500 * PRICE, 24).unwrap();
    e.subscribe(&a, round, 300 * PRICE).unwrap();
    e.subscribe(&b, round, 200 * PRICE).unwrap();
    let issuer = e.issuer.insecure_clone();
    e.close_offering(&issuer, round).unwrap();
    assert_eq!(e.offering(round).raised, 500 * PRICE);
    let closed_at = e.offering(round).closed_at;
    let stranger = Env::funded(&mut e.svm);
    e.revoke(&b.pubkey());
    expect_err(e.refund(&stranger, round, &b.pubkey(), None), "RefundNotAllowed");
    let now = e.now();
    e.warp_secs(closed_at + REFUND_GRACE_SECS - now);
    expect_err(e.refund(&stranger, round, &b.pubkey(), None), "RefundNotAllowed");
    e.warp_secs(1);
    e.approve(&b.pubkey(), HK).unwrap();
    expect_err(e.refund(&stranger, round, &b.pubkey(), None), "RefundNotAllowed");
    e.revoke(&b.pubkey());
    let ix = Instruction::new_with_bytes(
        e.pid,
        &rail::instruction::Refund {}.data(),
        rail::accounts::Refund {
            caller: stranger.pubkey(),
            config: e.config,
            offering: e.offering_pda(round),
            subscription: e.sub_pda(round, &a.pubkey()),
            investor: e.investor_pda(&b.pubkey()),
            usdc_mint: e.usdc,
            owner_usdc: ata(&a.pubkey(), &e.usdc, &spl::ID),
            usdc_vault: pda(&[USDC_VAULT_SEED], &e.pid),
            token_program: spl::ID,
        }
        .to_account_metas(None),
    );
    expect_err(e.send(&[ix], &[&stranger]), "ConstraintSeeds");
    e.refund(&stranger, round, &b.pubkey(), None).unwrap();
    assert_eq!(e.usdc_of(&b.pubkey()), 200 * PRICE);
    assert_eq!(e.offering(round).raised, 300 * PRICE);
    e.refund(&a, round, &a.pubkey(), None).unwrap();
    assert_eq!(e.offering(round).raised, 0);
    let failed = e.open_offering(500 * PRICE, 1).unwrap();
    let c = e.investor(100 * PRICE, SG);
    e.subscribe(&c, failed, 100 * PRICE).unwrap();
    e.warp_secs(3601);
    e.close_offering(&issuer, failed).unwrap();
    e.refund(&stranger, failed, &c.pubkey(), None).unwrap();
    assert_eq!(e.offering(failed).raised, 100 * PRICE);
}


#[test]
fn pledged_units_stay_put_until_released_or_foreclosed() {
    let mut e = Env::new();
    let a = e.investor(310 * PRICE, SG);
    let b = e.investor(500 * PRICE, HK);
    let c = e.investor(PRICE, SG);
    e.funded_round(&[(&a, 300), (&b, 400)]);
    let stranger = Env::funded(&mut e.svm);
    let due = e.now() + 1_000;
    expect_err(e.pledge(&a, &stranger, 200, due), "AccountNotInitialized");
    expect_err(e.pledge(&a, &a, 200, due), "ConstraintDuplicateMutableAccount");
    expect_err(e.pledge(&a, &c, 200, due), "LenderMustHold");
    expect_err(e.pledge(&a, &b, 200, e.now() + MAX_PLEDGE_SECS + 1), "DeadlineTooFar");
    expect_err(e.pledge(&a, &b, 301, due), "InsufficientUnits");
    expect_err(e.pledge(&a, &b, 0, due), "BadAmount");
    expect_err(e.pledge(&a, &b, 200, e.now()), "BadDeadline");
    e.pledge(&a, &b, 200, due).unwrap();
    expect_err(e.pledge(&a, &b, 50, due), "already in use");
    expect_err(e.transfer_units(&a, &c, 101), "UnitsPledged");
    let wrong = e.pledge_pda(&c.pubkey());
    let mut ix = e.transfer_ix(&a.pubkey(), &c.pubkey(), 101);
    for meta in ix.accounts.iter_mut().filter(|m| m.pubkey == e.pledge_pda(&a.pubkey())) {
        meta.pubkey = wrong;
    }
    expect_err(e.send(&[ix], &[&a, &c]), "ConstraintSeeds");
    let shares = ata(&a.pubkey(), &e.shares, &t22::ID);
    let revoke = t22::instruction::revoke(&t22::ID, &shares, &a.pubkey(), &[]).unwrap();
    expect_err(e.send(&[revoke], &[&a]), "Custom(17)");
    e.transfer_units(&a, &c, 100).unwrap();
    expect_err(e.foreclose(&b, &a.pubkey()), "PledgeNotDue");
    expect_err(e.foreclose(&c, &a.pubkey()), "NotLender");
    expect_err(e.release(&c, &a.pubkey()), "NotLender");
    expect_err(e.release(&a, &a.pubkey()), "NotLender");
    e.release(&b, &a.pubkey()).unwrap();
    e.transfer_units(&a, &c, 50).unwrap();
    assert_eq!(e.inv(&a.pubkey()).units, 150);

    let due = e.now() + 1_000;
    e.pledge(&a, &b, 150, due).unwrap();
    let lease = e.add_asset("lease", AssetKind::FixedIncome);
    e.distribute(lease, 1, 700 * USDC).unwrap();
    e.warp_secs(1_001);
    e.revoke(&b.pubkey());
    expect_err(e.foreclose(&b, &a.pubkey()), "NotEligible");
    e.approve(&b.pubkey(), HK).unwrap();
    e.foreclose(&b, &a.pubkey()).unwrap();
    assert_eq!((e.inv(&a.pubkey()).units, e.inv(&b.pubkey()).units, e.config().holder_count), (0, 550, 2));
    assert_eq!((e.shares_of(&a.pubkey()), e.shares_of(&b.pubkey())), (0, 550));
    assert_eq!(e.token_state(&ata(&b.pubkey(), &e.shares, &t22::ID)), 2);
    assert!(e.svm.get_account(&e.pledge_pda(&a.pubkey())).map_or(true, |x| x.data.is_empty()));
    let before = e.usdc_of(&a.pubkey());
    e.claim_distribution(&a).unwrap();
    assert_eq!(e.usdc_of(&a.pubkey()) - before, 150 * USDC);
    expect_err(e.foreclose(&b, &a.pubkey()), "AccountNotInitialized");

    e.transfer_units(&b, &a, 50).unwrap();
    let due = e.now() + 10;
    expect_err(e.pledge(&c, &b, 150, due), "HolderLimitExceeded");
    e.pledge(&c, &b, 100, due).unwrap();
    e.transfer_units(&a, &b, 50).unwrap();
    e.warp_secs(11);
    expect_err(e.foreclose(&b, &c.pubkey()), "HolderLimitExceeded");
    e.warp_secs(10 * MAX_PLEDGE_SECS);
    expect_err(e.release(&c, &c.pubkey()), "NotLender");
    expect_err(e.transfer_units(&c, &a, 51), "UnitsPledged");
    let side = Keypair::new();
    let rent = e.svm.minimum_balance_for_rent_exemption(165);
    let make = anchor_lang::solana_program::system_instruction::create_account(&c.pubkey(), &side.pubkey(), rent, 165, &spl::ID);
    let init = spl::instruction::initialize_account3(&spl::ID, &side.pubkey(), &e.usdc, &b.pubkey()).unwrap();
    e.send(&[make, init], &[&c, &side]).unwrap();
    let mut ix = Instruction::new_with_bytes(
        e.pid,
        &rail::instruction::RepayPledge {}.data(),
        rail::accounts::RepayPledge {
            owner: c.pubkey(),
            config: e.config,
            pledge: e.pledge_pda(&c.pubkey()),
            usdc_mint: e.usdc,
            owner_usdc: ata(&c.pubkey(), &e.usdc, &spl::ID),
            lender_usdc: side.pubkey(),
            lending: e.lending_pda(&b.pubkey()),
            token_program: spl::ID,
        }
        .to_account_metas(None),
    );
    expect_err(e.send(&[ix.clone()], &[&c]), "NotLender");
    ix.accounts.iter_mut().filter(|m| m.pubkey == side.pubkey()).for_each(|m| m.pubkey = ata(&b.pubkey(), &e.usdc, &spl::ID));
    e.send(&[ix], &[&c]).unwrap();
    e.transfer_units(&c, &a, 51).unwrap();
}

#[test]
fn a_pledge_carries_its_loan_and_repayment() {
    let mut e = Env::new();
    let a = e.investor(300 * PRICE, SG);
    let b = e.investor(500 * PRICE, HK);
    e.funded_round(&[(&a, 300), (&b, 400)]);
    let due = e.now() + 1_000;
    expect_err(e.pledge_for(&a, &b, 100, due, 0, 0), "BadAmount");
    expect_err(e.pledge_for(&a, &b, 100, due, 50 * PRICE, 49 * PRICE), "BadAmount");
    expect_err(e.pledge_for(&a, &b, 100, due, 101 * PRICE, 101 * PRICE), "Custom(1)");
    assert!(e.svm.get_account(&e.pledge_pda(&a.pubkey())).map_or(true, |x| x.data.is_empty()));
    e.pledge_for(&a, &b, 100, due, 50 * PRICE, 51 * PRICE).unwrap();
    assert_eq!((e.usdc_of(&a.pubkey()), e.usdc_of(&b.pubkey())), (50 * PRICE, 50 * PRICE));
    let c = e.investor(0, SG);
    expect_err(e.repay(&a, &c.pubkey()), "NotLender");
    expect_err(e.repay(&a, &b.pubkey()), "Custom(1)");
    e.fund_usdc(&a.pubkey(), PRICE);
    e.repay(&a, &b.pubkey()).unwrap();
    assert_eq!((e.usdc_of(&a.pubkey()), e.usdc_of(&b.pubkey())), (0, 101 * PRICE));
    e.transfer_units(&a, &b, 200).unwrap();
    expect_err(e.repay(&a, &b.pubkey()), "AccountNotInitialized");
}

#[test]
fn a_lender_cannot_block_repayment_by_handing_its_usdc_account_away() {
    let mut e = Env::new();
    let a = e.investor(301 * PRICE, SG);
    let b = e.investor(500 * PRICE, HK);
    e.funded_round(&[(&a, 300), (&b, 400)]);
    let due = e.now() + 1_000;
    e.pledge_for(&a, &b, 100, due, 50 * PRICE, 51 * PRICE).unwrap();
    let other = Env::funded(&mut e.svm);
    let b_usdc = ata(&b.pubkey(), &e.usdc, &spl::ID);
    let hand = spl::instruction::set_authority(&spl::ID, &b_usdc, Some(&other.pubkey()), spl::instruction::AuthorityType::AccountOwner, &b.pubkey(), &[]).unwrap();
    e.send(&[hand], &[&b]).unwrap();
    e.repay(&a, &b.pubkey()).unwrap();
    assert_eq!(e.token_amount(&b_usdc), 101 * PRICE);
    e.warp_secs(1_001);
    expect_err(e.foreclose(&b, &a.pubkey()), "AccountNotInitialized");
    e.transfer_units(&a, &b, 200).unwrap();
}

#[test]
fn a_lender_keeps_one_unit_so_foreclosure_needs_no_new_slot() {
    let mut e = Env::new();
    let a = e.investor(301 * PRICE, SG);
    let b = e.investor(500 * PRICE, HK);
    let c = e.investor(0, SG);
    let d = e.investor(0, SG);
    e.funded_round(&[(&a, 300), (&b, 400)]);
    let due = e.now() + 100;
    e.pledge_for(&a, &b, 100, due, 50 * PRICE, 51 * PRICE).unwrap();
    assert_eq!(e.open_loans(&b.pubkey()), 1);
    expect_err(e.transfer_units(&b, &c, 400), "LenderKeepsOne");
    e.transfer_units(&b, &c, 399).unwrap();
    expect_err(e.transfer_units(&a, &d, 1), "TooManyHolders");
    e.warp_secs(101);
    e.foreclose(&b, &a.pubkey()).unwrap();
    assert_eq!(e.open_loans(&b.pubkey()), 0);
    e.transfer_units(&b, &c, 101).unwrap();
}

#[test]
fn a_lender_cannot_pledge_or_lend_its_last_unit() {
    let mut e = Env::new();
    let a = e.investor(400 * PRICE, SG);
    let b = e.investor(500 * PRICE, HK);
    let c = e.investor(0, SG);
    e.funded_round(&[(&a, 300), (&b, 400)]);
    let due = e.now() + 100;
    e.pledge_for(&a, &b, 100, due, 50 * PRICE, 51 * PRICE).unwrap();
    expect_err(e.pledge_for(&b, &a, 400, due, 10 * PRICE, 10 * PRICE), "LenderKeepsOne");
    e.repay(&a, &b.pubkey()).unwrap();
    assert_eq!(e.open_loans(&b.pubkey()), 0);
    e.transfer_units(&b, &c, 100).unwrap();
    e.pledge_for(&b, &a, 300, due, 10 * PRICE, 10 * PRICE).unwrap();
    expect_err(e.pledge_for(&c, &b, 50, due, PRICE, PRICE), "LenderKeepsOne");
    e.release(&a, &b.pubkey()).unwrap();
    assert_eq!(e.open_loans(&a.pubkey()), 0);
}

#[test]
fn a_revoked_wallet_cannot_borrow_against_its_units() {
    let mut e = Env::new();
    let a = e.investor(301 * PRICE, SG);
    let b = e.investor(500 * PRICE, HK);
    e.funded_round(&[(&a, 300), (&b, 400)]);
    e.revoke(&a.pubkey());
    let due = e.now() + 100;
    expect_err(e.pledge_for(&a, &b, 100, due, 50 * PRICE, 51 * PRICE), "NotEligible");
}

#[test]
fn repayment_goes_through_after_the_lender_closes_its_usdc_account() {
    let mut e = Env::new();
    let a = e.investor(301 * PRICE, SG);
    let b = e.investor(500 * PRICE, HK);
    e.funded_round(&[(&a, 300), (&b, 400)]);
    let due = e.now() + 1_000;
    e.pledge_for(&a, &b, 100, due, 100 * PRICE, 101 * PRICE).unwrap();
    let b_usdc = ata(&b.pubkey(), &e.usdc, &spl::ID);
    let close = spl::instruction::close_account(&spl::ID, &b_usdc, &b.pubkey(), &b.pubkey(), &[]).unwrap();
    e.send(&[close], &[&b]).unwrap();
    expect_err(e.repay(&a, &b.pubkey()), "AccountNotInitialized");
    let mk = anchor_spl::associated_token::spl_associated_token_account::instruction::create_associated_token_account_idempotent(&a.pubkey(), &b.pubkey(), &e.usdc, &spl::ID);
    let pay = Instruction::new_with_bytes(
        e.pid,
        &rail::instruction::RepayPledge {}.data(),
        rail::accounts::RepayPledge {
            owner: a.pubkey(),
            config: e.config,
            pledge: e.pledge_pda(&a.pubkey()),
            usdc_mint: e.usdc,
            owner_usdc: ata(&a.pubkey(), &e.usdc, &spl::ID),
            lender_usdc: b_usdc,
            lending: e.lending_pda(&b.pubkey()),
            token_program: spl::ID,
        }
        .to_account_metas(None),
    );
    e.send(&[mk, pay], &[&a]).unwrap();
    assert_eq!(e.token_amount(&b_usdc), 101 * PRICE);
}

#[test]
fn only_the_issuer_withdraws_proceeds() {
    let mut e = Env::new();
    let a = e.investor(100 * PRICE, SG);
    e.funded_round(&[(&a, 100)]);
    let stranger = Env::funded(&mut e.svm);
    for who in [stranger, a.insecure_clone(), e.verifier.insecure_clone(), e.custodian.insecure_clone(), e.reporter.insecure_clone()] {
        expect_err(e.withdraw_proceeds_as(&who, PRICE), "NotIssuer");
        assert_eq!(e.usdc_of(&who.pubkey()), 0);
    }
    assert_eq!(e.token_amount(&pda(&[USDC_VAULT_SEED], &e.pid)), 100 * PRICE);
    assert_eq!(e.config().proceeds_available, 100 * PRICE);
    e.withdraw_proceeds(100 * PRICE).unwrap();
}

#[test]
fn only_the_issuer_opens_an_offering() {
    let mut e = Env::new();
    let stranger = Env::funded(&mut e.svm);
    for who in [stranger, e.verifier.insecure_clone(), e.custodian.insecure_clone(), e.reporter.insecure_clone()] {
        expect_err(e.open_offering_as(&who, 10 * PRICE, 24).map(|_| ()), "NotIssuer");
    }
    let c = e.config();
    assert_eq!((c.current_round, c.round_open), (0, false));
    assert_eq!(e.open_offering(10 * PRICE, 24).unwrap(), 1);
}

#[test]
fn only_the_issuer_deposits_a_distribution() {
    let mut e = Env::new();
    let a = e.investor(100 * PRICE, SG);
    e.funded_round(&[(&a, 100)]);
    let lease = e.add_asset("lease", AssetKind::FixedIncome);
    let stranger = Env::funded(&mut e.svm);
    for who in [stranger, a.insecure_clone(), e.reporter.insecure_clone()] {
        expect_err(e.distribute_as(&who, lease, 1, 100 * USDC), "NotIssuer");
    }
    assert_eq!(e.config().acc_per_unit, 0);
    assert_eq!(e.token_amount(&pda(&[DIST_VAULT_SEED], &e.pid)), 0);
    expect_err(e.claim_distribution(&a), "NothingToClaim");
    e.distribute(lease, 1, 100 * USDC).unwrap();
}

#[test]
fn only_the_issuer_adds_an_asset() {
    let mut e = Env::new();
    let stranger = Env::funded(&mut e.svm);
    for who in [stranger, e.verifier.insecure_clone(), e.custodian.insecure_clone(), e.reporter.insecure_clone()] {
        expect_err(e.add_asset_as(&who, "lease", AssetKind::FixedIncome).map(|_| ()), "NotIssuer");
    }
    assert_eq!(e.config().asset_count, 0);
    assert_eq!(e.add_asset("lease", AssetKind::FixedIncome), 1);
}

#[test]
fn only_the_verifier_revokes() {
    let mut e = Env::new();
    let a = e.investor(0, SG);
    let stranger = Env::funded(&mut e.svm);
    for who in [stranger, a.insecure_clone(), e.issuer.insecure_clone(), e.custodian.insecure_clone(), e.reporter.insecure_clone()] {
        expect_err(e.revoke_as(&who, &a.pubkey()), "NotVerifier");
    }
    assert!(e.inv(&a.pubkey()).eligible);
    e.revoke(&a.pubkey());
    assert!(!e.inv(&a.pubkey()).eligible);
}

#[test]
fn claiming_units_stops_at_the_holder_count_limit() {
    let mut e = Env::new();
    let ks: Vec<Keypair> = (0..MAX_HOLDERS + 1).map(|_| e.investor(PRICE, SG)).collect();
    let round = e.open_offering(ks.len() as u64 * PRICE, 24).unwrap();
    for k in &ks {
        e.subscribe(k, round, PRICE).unwrap();
    }
    let issuer = e.issuer.insecure_clone();
    e.close_offering(&issuer, round).unwrap();
    e.attest(ks.len() as u64).unwrap();
    let (last, first) = ks.split_last().unwrap();
    for k in first {
        e.claim_units(k, round).unwrap();
    }
    expect_err(e.claim_units(last, round), "TooManyHolders");
    let c = e.config();
    assert_eq!((c.holder_count, c.issued_units, c.proceeds_available), (MAX_HOLDERS, 3, 3 * PRICE));
    assert_eq!(e.shares_of(&last.pubkey()), 0);
    e.transfer_units(&first[0], &first[1], 1).unwrap();
    e.claim_units(last, round).unwrap();
    assert_eq!(e.config().holder_count, MAX_HOLDERS);
    assert_eq!(e.shares_of(&last.pubkey()), 1);
}

#[test]
fn claiming_units_stops_at_the_per_holder_limit() {
    let mut e = Env::new();
    let a = e.investor(800 * PRICE, SG);
    let issuer = e.issuer.insecure_clone();
    let r1 = e.open_offering(400 * PRICE, 24).unwrap();
    e.subscribe(&a, r1, 400 * PRICE).unwrap();
    e.close_offering(&issuer, r1).unwrap();
    let r2 = e.open_offering(400 * PRICE, 24).unwrap();
    e.subscribe(&a, r2, 400 * PRICE).unwrap();
    e.close_offering(&issuer, r2).unwrap();
    e.attest(800).unwrap();
    e.claim_units(&a, r1).unwrap();
    expect_err(e.claim_units(&a, r2), "HolderLimitExceeded");
    let c = e.config();
    assert_eq!((c.issued_units, c.proceeds_available), (400, 400 * PRICE));
    assert_eq!((e.inv(&a.pubkey()).units, e.shares_of(&a.pubkey())), (400, 400));
    e.refund(&a, r2, &a.pubkey(), None).unwrap();
    assert_eq!(e.usdc_of(&a.pubkey()), 400 * PRICE);
}

#[test]
fn units_received_after_a_distribution_earn_nothing_from_it() {
    let mut e = Env::new();
    let a = e.investor(300 * PRICE, SG);
    let b = e.investor(100 * PRICE, HK);
    let c = e.investor(0, SG);
    e.funded_round(&[(&a, 300), (&b, 100)]);
    let lease = e.add_asset("lease", AssetKind::FixedIncome);
    e.distribute(lease, 1, 4_000 * USDC).unwrap();
    e.transfer_units(&b, &a, 100).unwrap();
    e.transfer_units(&a, &c, 100).unwrap();
    assert_eq!((e.inv(&a.pubkey()).pending, e.inv(&b.pubkey()).pending, e.inv(&c.pubkey()).pending), (3_000 * USDC, 1_000 * USDC, 0));
    let (a0, b0, c0) = (e.usdc_of(&a.pubkey()), e.usdc_of(&b.pubkey()), e.usdc_of(&c.pubkey()));
    expect_err(e.claim_distribution(&c), "NothingToClaim");
    e.claim_distribution(&a).unwrap();
    e.claim_distribution(&b).unwrap();
    assert_eq!(e.usdc_of(&a.pubkey()) - a0, 3_000 * USDC);
    assert_eq!(e.usdc_of(&b.pubkey()) - b0, 1_000 * USDC);
    assert_eq!(e.token_amount(&pda(&[DIST_VAULT_SEED], &e.pid)), 0);
    e.distribute(lease, 2, 4_000 * USDC).unwrap();
    e.claim_distribution(&a).unwrap();
    e.claim_distribution(&c).unwrap();
    expect_err(e.claim_distribution(&b), "NothingToClaim");
    assert_eq!(e.usdc_of(&a.pubkey()) - a0, 6_000 * USDC);
    assert_eq!(e.usdc_of(&c.pubkey()) - c0, 1_000 * USDC);
    assert_eq!(e.token_amount(&pda(&[DIST_VAULT_SEED], &e.pid)), 0);
}

#[test]
fn uneven_distributions_round_down_and_never_overdraw_the_vault() {
    let mut e = Env::new();
    let a = e.investor(3 * PRICE, SG);
    let b = e.investor(4 * PRICE, HK);
    e.funded_round(&[(&a, 3), (&b, 4)]);
    let lease = e.add_asset("lease", AssetKind::FixedIncome);
    let vault = pda(&[DIST_VAULT_SEED], &e.pid);
    let (a0, b0) = (e.usdc_of(&a.pubkey()), e.usdc_of(&b.pubkey()));
    e.distribute(lease, 1, 10).unwrap();
    e.claim_distribution(&a).unwrap();
    assert_eq!(e.usdc_of(&a.pubkey()) - a0, 4);
    e.distribute(lease, 2, 10).unwrap();
    e.claim_distribution(&a).unwrap();
    e.claim_distribution(&b).unwrap();
    assert_eq!(e.usdc_of(&a.pubkey()) - a0, 8);
    assert_eq!(e.usdc_of(&b.pubkey()) - b0, 11);
    assert_eq!(e.token_amount(&vault), 1);
    expect_err(e.claim_distribution(&a), "NothingToClaim");
    expect_err(e.claim_distribution(&b), "NothingToClaim");
    e.distribute(lease, 3, 1).unwrap();
    expect_err(e.claim_distribution(&a), "NothingToClaim");
    expect_err(e.claim_distribution(&b), "NothingToClaim");
    assert_eq!(e.token_amount(&vault), 2);
}

#[test]
fn initialize_works_when_the_mint_address_already_holds_lamports() {
    for lamports in [1, 100_000_000_000] {
        let mut e = Env::bare();
        let mut seeded = e.svm.get_account(&e.issuer.pubkey()).unwrap();
        seeded.lamports = lamports;
        e.svm.set_account(e.shares, seeded).unwrap();
        let issuer = e.issuer.insecure_clone();
        e.initialize_as(&issuer).unwrap();
        let mint = e.svm.get_account(&e.shares).unwrap();
        let rent = e.svm.minimum_balance_for_rent_exemption(mint.data.len());
        assert_eq!(mint.owner, t22::ID);
        assert_eq!(mint.lamports, lamports.max(rent));
        let a = e.investor(PRICE, SG);
        e.funded_round(&[(&a, 1)]);
        assert_eq!(e.shares_of(&a.pubkey()), 1);
        assert_eq!(e.token_state(&ata(&a.pubkey(), &e.shares, &t22::ID)), 2);
    }
}

#[test]
fn a_wallet_cannot_lend_to_itself_through_a_second_usdc_account() {
    let mut e = Env::new();
    let a = e.investor(300 * PRICE, SG);
    e.funded_round(&[(&a, 300)]);
    let side = Keypair::new();
    let rent = e.svm.minimum_balance_for_rent_exemption(165);
    let make = anchor_lang::solana_program::system_instruction::create_account(&a.pubkey(), &side.pubkey(), rent, 165, &spl::ID);
    let init = spl::instruction::initialize_account3(&spl::ID, &side.pubkey(), &e.usdc, &a.pubkey()).unwrap();
    e.send(&[make, init], &[&a, &side]).unwrap();
    let ix = Instruction::new_with_bytes(
        e.pid,
        &rail::instruction::PledgeUnits { units: 100, due: e.now() + 1_000, lent: USDC, repay: USDC }.data(),
        rail::accounts::PledgeUnits {
            owner: a.pubkey(),
            config: e.config,
            investor: e.investor_pda(&a.pubkey()),
            lender: a.pubkey(),
            lender_investor: e.investor_pda(&a.pubkey()),
            pledge: e.pledge_pda(&a.pubkey()),
            lending: e.lending_pda(&a.pubkey()),
            lender_pledge: e.pledge_pda(&a.pubkey()),
            owner_lending: e.lending_pda(&a.pubkey()),
            share_mint: e.shares,
            owner_shares: ata(&a.pubkey(), &e.shares, &t22::ID),
            usdc_mint: e.usdc,
            lender_usdc: side.pubkey(),
            owner_usdc: ata(&a.pubkey(), &e.usdc, &spl::ID),
            token_program: spl::ID,
            token_2022_program: t22::ID,
            system_program: system_program::ID,
        }
        .to_account_metas(None),
    );
    expect_err(e.send(&[ix], &[&a]), "SameAccount");
}
