// Prints the on-chain state of the rail (read-only).
import * as anchor from "@anchor-lang/core";
import { Connection, Keypair, PublicKey } from "@solana/web3.js";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
const ROOT = path.join(path.dirname(fileURLToPath(import.meta.url)), "..");
const idl = JSON.parse(fs.readFileSync(path.join(ROOT, "idl/rail.json"), "utf8"));
const conn = new Connection(process.env.RPC_URL ?? "https://api.devnet.solana.com", "confirmed");
const program = new anchor.Program(idl, new anchor.AnchorProvider(conn, new anchor.Wallet(Keypair.generate()), {}));
const pda = (...s) => PublicKey.findProgramAddressSync(s, program.programId)[0];
const c = await program.account.config.fetch(pda(Buffer.from("config")));
const bal = async (seed) => (await conn.getTokenAccountBalance(pda(Buffer.from(seed)))).value.uiAmountString;
console.log(JSON.stringify({ issued: c.issuedUnits.toString(), cap: c.capUnits.toString(), holders: c.holderCount, round: c.currentRound, roundOpen: c.roundOpen, proceeds: c.proceedsAvailable.toString(), assets: c.assetCount, usdcVault: await bal("usdc-vault"), distVault: await bal("dist-vault") }));
