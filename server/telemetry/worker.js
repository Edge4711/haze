// Cloudflare Worker `haze-ping`: stores the five fields of the body in D1. The app carries no key.
// Request headers and the IP are never read, and Worker logs are off (wrangler.toml).
const RULES = {
  id: /^[0-9a-f]{32}$/,
  version: /^[0-9A-Za-z.+-]{1,20}$/,
  os: /^[a-z0-9_]{1,16}$/,
  arch: /^[a-z0-9_]{1,16}$/,
};
const AMP = /^[0-9a-f]{4}$/;

const reply = (status) => new Response(null, { status });

export default {
  async fetch(req, env) {
    if (req.method !== "POST") return reply(405);
    const text = await req.text();
    if (text.length > 300) return reply(413);
    let b;
    try {
      b = JSON.parse(text);
    } catch {
      return reply(400);
    }
    const ok = Object.entries(RULES).every(([k, re]) => typeof b?.[k] === "string" && re.test(b[k]));
    const amp = b?.amp ?? null;
    if (!ok || (amp !== null && !(typeof amp === "string" && AMP.test(amp)))) return reply(400);
    // a start without an amp must not erase the amp already reported today
    await env.DB.prepare(
      "insert into pings (id, version, os, arch, amp) values (?, ?, ?, ?, ?) " +
        "on conflict (id, day) do update set version = excluded.version, amp = coalesce(excluded.amp, amp)",
    )
      .bind(b.id, b.version, b.os, b.arch, amp)
      .run();
    return reply(204);
  },
};
