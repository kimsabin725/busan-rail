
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
        // A transaction that lacks a required signature never reaches the chain.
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
                token_2022_program: t22::ID,
            }
            .to_account_metas(None),
        )
    }

    /// The same transfer with the receiver not marked as a signer, so that the transaction
    /// reaches the chain and the program itself has to refuse it.
    fn transfer_without_receiver_signature(&mut self, from: &Keypair, to: &Pubkey, units: u64) -> Result<(), String> {
        let mut ix = self.transfer_ix(&from.pubkey(), to, units);
        for meta in ix.accounts.iter_mut().filter(|m| m.pubkey == *to) {
            meta.is_signer = false;
        }
        self.send(&[ix], &[from])
    }

    /// Both sides sign.
    fn transfer_units(&mut self, from: &Keypair, to: &Keypair, units: u64) -> Result<(), String> {
        let ix = self.transfer_ix(&from.pubkey(), &to.pubkey(), units);
        if from.pubkey() == to.pubkey() {
            self.send(&[ix], &[from])
        } else {
            self.send(&[ix], &[from, to])
        }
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
                record: pda(&[DISTRIBUTION_SEED, &asset_id.to_le_bytes(), &period.to_le_bytes()], &self.pid),
                dist_vault: pda(&[DIST_VAULT_SEED], &self.pid),
                token_program: spl::ID,
                system_program: system_program::ID,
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

