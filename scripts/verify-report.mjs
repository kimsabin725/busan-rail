import { Connection, PublicKey } from "@solana/web3.js";
import fs from "node:fs";
import path from "node:path";
import crypto from "node:crypto";
import { fileURLToPath } from "node:url";

const ROOT = path.join(path.dirname(fileURLToPath(import.meta.url)), "..");
const PID = new PublicKey(JSON.parse(fs.readFileSync(path.join(ROOT, "idl/rail.json"), "utf8")).address);
const [asset, period, file] = [Number(process.argv[2] ?? 4), Number(process.argv[3] ?? 2025), process.argv[4] ?? "data/emsa_thetis-mrv_2025_v96_korean-operators.csv"];
const u32 = (n) => { const b = Buffer.alloc(4); b.writeUInt32LE(n); return b; };
const report = PublicKey.findProgramAddressSync([Buffer.from("report"), u32(asset), u32(period)], PID)[0];
const conn = new Connection(process.env.RPC_URL ?? "https://api.devnet.solana.com", "confirmed");
const acc = await conn.getAccountInfo(report);
if (!acc) { console.error("체인에 이 자산·기간의 보고가 없습니다"); process.exit(1); }
const onChain = acc.data.subarray(16, 48).toString("hex");
const local = crypto.createHash("sha256").update(fs.readFileSync(path.join(ROOT, file))).digest("hex");
console.log("보고 계정", report.toBase58());
console.log("체인의 해시", onChain);
console.log("파일의 해시", local, `(${file})`);
console.log(onChain === local ? "일치: 이 파일이 보고 기관이 제출한 자료와 같습니다" : "불일치: 파일이 제출 뒤에 바뀌었거나 다른 자료입니다");
if (onChain !== local) process.exit(1);
const RATE_PER_HOUR = 0.02, CLOSE = 202512;
const hours = fs.readFileSync(path.join(ROOT, file), "utf8").trim().split("\n").slice(1).reduce((t, l) => t + Number(l.split(",").at(-3)), 0);
const expected = Math.round(hours * RATE_PER_HOUR * 1e6);
const record = PublicKey.findProgramAddressSync([Buffer.from("dist"), u32(asset), u32(CLOSE)], PID)[0];
const rec = await conn.getAccountInfo(record);
if (!rec) { console.log("산식으로 계산한 분배 기록은 아직 체인에 없습니다"); process.exit(0); }
const paid = Number(rec.data.readBigUInt64LE(16));
console.log(`해상 시간 합계 ${hours.toFixed(2)}시간 × 시간당 ${RATE_PER_HOUR} USDC = ${(expected / 1e6).toFixed(6)} USDC`);
console.log(`체인의 분배 기록 ${(paid / 1e6).toFixed(6)} USDC`, paid === expected ? "(일치)" : "(불일치)");
process.exit(paid === expected ? 0 : 1);
