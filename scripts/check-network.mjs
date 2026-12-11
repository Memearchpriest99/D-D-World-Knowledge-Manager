// Fails when network-capable code appears where ADR 0006 forbids it. Run with: npm run check:network
import { fileURLToPath } from "node:url";
import { checkNetwork } from "./lib/network.mjs";

const root = fileURLToPath(new URL("..", import.meta.url));
const problems = checkNetwork(root);
if (problems.length > 0) {
  console.error("Network allow-list violated (ADR 0006):");
  for (const p of problems) console.error(`  - ${p}`);
  process.exit(1);
}
console.log("check:network ok: no fetch/XMLHttpRequest/WebSocket/EventSource in src/, no network crate outside the allow-list");
