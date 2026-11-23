// Secret masking for everything the extension hands to the model.
//
// Ported from whg517/browser-bridge, extension/src/shared/masking.ts
// (Apache License 2.0; source tarball retrieved 2026-11-23, newest release
// in its CHANGELOG: 0.7.1).
// Changes: plain JS without a build step; shared with the page agent through
// `globalThis.__mahcodeMask`; maskSensitive keeps key names readable and masks
// the values of secret-named keys; added maskUrl, maskText, isSensitiveField.
// The daemon applies the same catalogue again (crates/mahcode-browser/src/mask.rs).
//
// Classic script on purpose: injected into pages before content/agent.js and
// imported for its side effect by the service worker. Pure functions only.

(() => {
  if (globalThis.__mahcodeMask) return;

  // Keys/values whose name hints at a secret.
  const SENSITIVE_KEY = /(token|cookie|password|passwd|secret|api[_-]?key|auth|cred|session)/i;
  // Form fields whose value is never shown (name / id / autocomplete).
  const SENSITIVE_FIELD = /password|passwd|card|cc-|cvc|cvv|ssn|secret|token|otp/i;

  // Apply the credential-pattern catalogue to a string.
  function maskPatterns(s) {
    let out = String(s);
    out = out.replace(/\bsk[-_][A-Za-z0-9_-]{16,}/g, "••••[key]"); // OpenAI / Anthropic / Stripe
    out = out.replace(/\bgh[pousr]_[A-Za-z0-9]{16,}/g, "••••[key]"); // GitHub
    out = out.replace(/\bxox[baprs]-[A-Za-z0-9-]{10,}/g, "••••[key]"); // Slack
    out = out.replace(/\bAKIA[0-9A-Z]{16}\b/g, "••••[key]"); // AWS access key id
    out = out.replace(/\bAIza[0-9A-Za-z_-]{35}/g, "••••[key]"); // Google API key
    out = out.replace(/\bey[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{4,}\.[A-Za-z0-9_-]{4,}/g, "••••[jwt]");
    out = out.replace(/\b[a-fA-F0-9]{32,}\b/g, "••••[hex]"); // secrets, hashes, API keys
    out = out.replace(/\b\d{12,}\b/g, "••••[num]"); // card numbers, account ids
    out = out.replace(/\bbearer\s+[A-Za-z0-9._~+/-]{8,}=*/gi, "Bearer ••••[redacted]");
    out = out.replace(/(?:bearer|token|password|secret|api[_-]?key)\s*[:=]\s*\S+/gi, "••••[redacted]");
    return out;
  }

  // Short values pass through; otherwise apply the catalogue, then full-mask
  // when the whole string reads like a bare credential.
  function maskString(s) {
    if (s.length < 8) return s;
    if (SENSITIVE_KEY.test(s) && !/\s/.test(s)) return "••••[sensitive]";
    return maskPatterns(s);
  }

  // Mask a value using its key as evidence: a secret-named entry is masked outright.
  function maskNamedValue(key, value) {
    if (typeof value !== "string" || value === "") return value;
    if (SENSITIVE_KEY.test(key)) return "••••[sensitive]";
    return maskString(value);
  }

  // Mask a long integer that looks card-like / id-like.
  function maskNumber(n) {
    return Number.isInteger(n) && Math.abs(n) >= 1e11 ? "••••[num]" : n;
  }

  // Mask a key name (not value) when it hints at a secret.
  function maskKeyName(key) {
    return SENSITIVE_KEY.test(key) ? `••••${key.slice(-2)}` : key;
  }

  // Recursively mask a JSON-ish value (eval results, storage dumps).
  function maskSensitive(value) {
    if (value === null || value === undefined) return value;
    if (typeof value === "string") return maskString(value);
    if (typeof value === "number") return maskNumber(value);
    if (Array.isArray(value)) return value.map(maskSensitive);
    if (typeof value === "object") {
      const out = {};
      // Key names stay readable; a secret-named key masks its string value.
      for (const k of Object.keys(value)) out[k] = typeof value[k] === "string" ? maskNamedValue(k, value[k]) : maskSensitive(value[k]);
      return out;
    }
    return value;
  }

  // Free text (page text, console lines, response bodies).
  function maskText(s) {
    return maskPatterns(String(s ?? ""));
  }

  // `k=v&k=v` with each value masked by its key (query strings, OAuth fragments).
  function maskPairs(pairs) {
    return pairs.split("&").map((pair) => {
      const at = pair.indexOf("=");
      if (at < 0) return maskPatterns(pair);
      let key = pair.slice(0, at);
      try {
        key = decodeURIComponent(key);
      } catch {}
      return `${pair.slice(0, at)}=${maskNamedValue(key, pair.slice(at + 1))}`;
    }).join("&");
  }

  // URL with credentials, secret-named query/fragment values and token
  // shapes masked; the rest stays as written.
  function maskUrl(url) {
    const match = /^([a-z][a-z0-9+.-]*:\/\/)(?:[^@/?#]*@)?([^?#]*)(\?[^#]*)?(#.*)?$/i.exec(String(url));
    if (!match) return maskPatterns(url);
    const [, scheme, rest, query, hash] = match;
    const userinfo = /^[a-z][a-z0-9+.-]*:\/\/[^@/?#]*@/i.test(url) ? "••••@" : "";
    let out = scheme + userinfo + maskPatterns(rest);
    if (query) out += `?${maskPairs(query.slice(1))}`;
    if (hash) out += hash.includes("=") ? `#${maskPairs(hash.slice(1))}` : maskPatterns(hash);
    return out;
  }

  // Whether a form control's value must not leave the page.
  function isSensitiveField(el) {
    return el.type === "password" || SENSITIVE_FIELD.test(`${el.name || ""} ${el.id || ""} ${el.autocomplete || ""}`);
  }

  globalThis.__mahcodeMask = Object.freeze({
    SENSITIVE_KEY, maskPatterns, maskString, maskNamedValue, maskNumber, maskKeyName, maskSensitive, maskText, maskUrl, isSensitiveField,
  });
})();
