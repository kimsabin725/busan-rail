import * as anchor from "@anchor-lang/core";
import { Connection, Keypair, PublicKey } from "@solana/web3.js";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
const ROOT = path.join(path.dirname(fileURLToPath(import.meta.url)), "..");
const idl = JSON.parse(fs.readFileSync(path.join(ROOT, "idl/rail.json"), "utf8"));
const URL_ = process.env.RPC_URL ?? "https://api.devnet.solana.com";
try {
const conn = new Connection(URL_, { commitment: "confirmed", fetch: (u, o) => fetch(u, { ...o, signal: AbortSignal.timeout(15000) }) });
const program = new anchor.Program(idl, new anchor.AnchorProvider(conn, new anchor.Wallet(Keypair.generate()), {}));
const pda = (...s) => PublicKey.findProgramAddressSync(s, program.programId)[0];
const c = await program.account.config.fetch(pda(Buffer.from("config")));
const bal = async (seed) => (await conn.getTokenAccountBalance(pda(Buffer.from(seed)))).value.uiAmountString;
console.log(JSON.stringify({ issued: c.issuedUnits.toString(), cap: c.capUnits.toString(), holders: c.holderCount, maxHolders: c.maxHolders, round: c.currentRound, roundOpen: c.roundOpen, proceeds: c.proceedsAvailable.toString(), assets: c.assetCount, usdcVault: await bal("usdc-vault"), distVault: await bal("dist-vault") }));
} catch (e) {
  console.error("devnet에서 읽지 못했습니다(" + URL_ + "): " + String(e.message || e).split("\n")[0].slice(0, 200) + "\n다른 RPC는 RPC_URL=<주소> node scripts/state.mjs 로 지정할 수 있습니다.");
  process.exit(1);
}
