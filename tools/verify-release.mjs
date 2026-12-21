// Offline check of a download against Mango's signed update manifest. Run from a
// trusted checkout. This reads the downloaded files without executing either one.
import { createHash, createPublicKey, verify } from "node:crypto";
import { readFileSync, statSync } from "node:fs";
import { dirname, join } from "node:path";

function check(file) {
  const linux = /\.AppImage$/i.test(file);
  const name = linux ? "mango-update-linux" : "mango-update";
  const manifest = join(dirname(file), name + ".json");
  if (statSync(manifest).size > 16 * 1024) throw new Error("Oversized update manifest");
  const { version, size, sha256, signature } = JSON.parse(readFileSync(manifest, "utf8"));
  const plain = /^(0|[1-9]\d{0,8})\.(0|[1-9]\d{0,8})\.(0|[1-9]\d{0,8})(-beta\.(0|[1-9]\d{0,8}))?$/;
  if (typeof version !== "string" || !plain.test(version) || (!linux && version.includes("-")) ||
      typeof sha256 !== "string" || !/^[0-9a-f]{64}$/i.test(sha256) ||
      typeof signature !== "string" || !/^[A-Za-z0-9+/]{86}==$/.test(signature.trim()) ||
      Buffer.from(signature.trim(), "base64").toString("base64") !== signature.trim()) {
    throw new Error("Invalid update manifest");
  }
  if (!Number.isSafeInteger(size) || size <= 0 || size > (linux ? 256 : 64) * 1024 * 1024 ||
      size !== statSync(file).size) throw new Error("Unexpected file size");

  // Read the same Ed25519 public key as the updater, even after a key rotation.
  const source = readFileSync(new URL("../src-tauri/src/self_update/manifest.rs", import.meta.url), "utf8");
  const block = /RELEASE_KEY: \[u8; 32\] = \[([^\]]+)\]/.exec(source)?.[1];
  const bytes = block?.match(/0x[0-9a-f]{2}/gi);
  if (bytes?.length !== 32) throw new Error("Cannot read Mango's release key");
  const x = Buffer.from(bytes.map(Number)).toString("base64url");
  const key = createPublicKey({ format: "jwk", key: { kty: "OKP", crv: "Ed25519", x } });
  const hash = sha256.toUpperCase();
  const text = `${name}/1\nversion ${version}\nsize ${size}\nsha256 ${hash}\n`;
  if (!verify(null, Buffer.from(text), key, Buffer.from(signature, "base64"))) {
    throw new Error("Mango's update signature does not match");
  }
  const digest = createHash("sha256").update(readFileSync(file)).digest("hex").toUpperCase();
  if (hash !== digest) throw new Error("File does not match the signed SHA-256");
  console.log(`Verified Mango ${version} (${linux ? "Linux" : "Windows"}) · ${size} bytes · SHA-256 ${digest}`);
}

if (process.argv.length !== 3 || !/\.(exe|AppImage)$/i.test(process.argv[2])) {
  console.error("Usage: node tools/verify-release.mjs <Mango.exe | Mango-x86_64.AppImage>");
  process.exitCode = 2;
} else {
  try {
    check(process.argv[2]);
  } catch (error) {
    console.error("Verification failed:", error.message);
    process.exitCode = 1;
  }
}
