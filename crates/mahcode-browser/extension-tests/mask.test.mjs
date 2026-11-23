import { test } from "node:test";
import assert from "node:assert/strict";
import "../extension/lib/mask.js";

const M = globalThis.__mahcodeMask;

test("mask.js installs a frozen shared API once", async () => {
  assert.ok(Object.isFrozen(M));
  await import("../extension/lib/mask.js?again");
  assert.equal(globalThis.__mahcodeMask, M);
});

test("JWT", () => {
  const jwt = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NSJ9.SflKxwRJSMeKKF2QT4fwpM";
  assert.equal(M.maskText(`the jwt ${jwt} here`), "the jwt ••••[jwt] here");
});

test("long hex, short hex kept", () => {
  assert.equal(M.maskText(`sha ${"a1".repeat(20)} end`), "sha ••••[hex] end");
  const short = "abcdef0123456789abcdef012345678"; // 31 chars
  assert.equal(M.maskText(`id ${short}`), `id ${short}`);
});

test("long digit runs, short numbers kept", () => {
  assert.equal(M.maskText("card 4111111111111111 ok"), "card ••••[num] ok");
  assert.equal(M.maskText("order 12345678901 ok"), "order 12345678901 ok");
});

test("provider keys", () => {
  const cases = [
    "sk-ant-api03-AbCdEfGhIjKlMnOpQrSt",
    "sk_live_51HxAbCdEfGhIjKlMnOp",
    "ghp_AbCdEfGhIjKlMnOpQrStUvWxYz0123456789",
    "gho_AbCdEfGhIjKlMnOpQr",
    "AKIAIOSFODNN7EXAMPLE",
    "xoxb-123456789012-abcdefghij",
    `AIza${"B".repeat(35)}`,
  ];
  for (const key of cases) assert.equal(M.maskText(`key ${key} end`), "key ••••[key] end", key);
});

test("Bearer and key=value secrets", () => {
  assert.equal(M.maskText("Authorization: Bearer abc.def-ghi_123"), "Authorization: Bearer ••••[redacted]");
  assert.equal(M.maskText("login password=hunter22 now"), "login ••••[redacted] now");
  assert.equal(M.maskText("api_key: s3cr3tvalue"), "••••[redacted]");
});

test("benign text is unchanged", () => {
  const benign = [
    "Hello world, order 12345 shipped on 2026-11-23.",
    "Price: 1,299.00 EUR — call +358 40 123 4567",
    "The session ended at 10:15; see the author list.",
    "skeleton key in the desk drawer",
    "https://example.com/docs/getting-started",
  ];
  for (const s of benign) {
    assert.equal(M.maskText(s), s);
    assert.equal(M.maskSensitive(s), s);
  }
  assert.equal(M.maskText(null), "");
});

test("maskString: short passes, bare secret-looking word is masked", () => {
  assert.equal(M.maskString("token"), "token");
  assert.equal(M.maskString("session_abcdef"), "••••[sensitive]");
});

test("maskUrl: userinfo", () => {
  assert.equal(M.maskUrl("https://user:pw@host.test/a/b"), "https://••••@host.test/a/b");
  assert.equal(M.maskUrl("https://host.test/a/b"), "https://host.test/a/b");
});

test("maskUrl: query values by key name", () => {
  assert.equal(
    M.maskUrl("https://host.test/cb?code=xyz&access_token=abcdefgh123&q=cats&page=2"),
    "https://host.test/cb?code=xyz&access_token=••••[sensitive]&q=cats&page=2",
  );
  assert.equal(M.maskUrl("https://h.test/?api%5Fkey=abcdefgh123"), "https://h.test/?api%5Fkey=••••[sensitive]");
  assert.equal(M.maskUrl("https://h.test/?flag"), "https://h.test/?flag");
});

test("maskUrl: fragment", () => {
  assert.equal(
    M.maskUrl("https://h.test/cb#id_token=eyJabcdefghij.eyJabcd.sigsig&state=ok"),
    "https://h.test/cb#id_token=••••[sensitive]&state=ok",
  );
  assert.equal(M.maskUrl("https://h.test/docs#section-2"), "https://h.test/docs#section-2");
});

test("maskUrl: token shapes in the path, non-URLs", () => {
  assert.equal(M.maskUrl(`https://h.test/hook/${"f".repeat(40)}`), "https://h.test/hook/••••[hex]");
  assert.equal(M.maskUrl("/relative?token=abc"), "/relative?••••[redacted]");
});

test("maskSensitive: secret-named keys, nesting, arrays, numbers", () => {
  const out = M.maskSensitive({
    password: "x",
    nested: { api_key: "longvalue123", Cookie: "a=b", title: "Inbox" },
    list: ["hello", "sk-abcdefghijklmnop1234"],
    card: 4111111111111111,
    count: 42,
    empty: "",
    nil: null,
  });
  assert.deepEqual(out, {
    password: "••••[sensitive]",
    nested: { api_key: "••••[sensitive]", Cookie: "••••[sensitive]", title: "Inbox" },
    list: ["hello", "••••[key]"],
    card: "••••[num]",
    count: 42,
    empty: "",
    nil: null,
  });
  assert.equal(M.maskNumber(3.5), 3.5);
  assert.equal(M.maskNumber(99999999999), 99999999999);
});

test("maskKeyName", () => {
  assert.equal(M.maskKeyName("session_id"), "••••id");
  assert.equal(M.maskKeyName("title"), "title");
});

test("isSensitiveField", () => {
  assert.ok(M.isSensitiveField({ type: "password" }));
  assert.ok(M.isSensitiveField({ type: "text", name: "cc-number" }));
  assert.ok(M.isSensitiveField({ type: "text", autocomplete: "cc-csc" }));
  assert.ok(M.isSensitiveField({ type: "text", id: "otp_code" }));
  assert.ok(M.isSensitiveField({ type: "text", name: "api_token" }));
  assert.ok(!M.isSensitiveField({ type: "email", name: "email", id: "login", autocomplete: "email" }));
});
