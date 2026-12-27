import { readFileSync } from "node:fs";

const rates = JSON.parse(readFileSync(new URL("./token-rates.json", import.meta.url), "utf8"));

// Pi separates fresh input, cache reads and writes. The native OpenAI wire
// format includes the latter two in input, so both price the same work once.
function estimate({ provider, model, usage }, input) {
  const { cacheRead = 0, cacheWrite = 0, output } = usage;
  const cost = usage.cost?.total ?? usage.cost;
  const rate = rates[provider]?.[model];
  if (Number.isFinite(cost) && cost > 0 && (provider !== "github-copilot" || !rate)) return cost;
  if (!Array.isArray(rate)) return;
  const offset = input > rate[4] ? 5 : 0;
  let amount = 0;
  for (const [i, n] of [usage.input, cacheRead, cacheWrite, output].entries()) {
    if (!n) continue;
    if (!Number.isFinite(rate[offset + i])) return;
    amount += rate[offset + i] * n;
  }
  return amount / 1e6;
}

export function keyPlan(provider) {
  if (provider === "opencode-go") return "OpenCode Go plan";
  if (provider === "zai" || provider === "zai-coding-cn") return "GLM Coding Plan";
  if (provider?.startsWith("qwen-token-plan")) return "Qwen Token Plan";
  if (provider?.startsWith("xiaomi-token-plan-")) return "Xiaomi Token Plan";
}

export function turnUsage(messages, subscription) {
  const replies = messages.filter(message => message.role === "assistant");
  if (!replies.length) return;
  let total = 0, input = 0, output = 0, cached = 0, missing = 0, usd = 0, unpriced = false, estimated = false;
  const copilot = replies.every(m => m.provider === "github-copilot");
  for (const reply of replies) {
    const u = reply.usage;
    const valid = [u?.input, u?.output, u?.cacheRead ?? 0, u?.cacheWrite ?? 0].every(n => Number.isSafeInteger(n) && n >= 0);
    const prompt = valid ? u.input + (u.cacheRead ?? 0) + (u.cacheWrite ?? 0) : 0;
    if (!valid || !(prompt + u.output)) missing++;
    else {
      total += u.totalTokens > 0 ? u.totalTokens : prompt + u.output;
      input += prompt;
      output += u.output;
      cached += u.cacheRead ?? 0;
    }
    const nano = u?.copilot_usage?.total_nano_aiu ?? reply.copilot_usage?.total_nano_aiu;
    if (copilot && Number.isSafeInteger(nano) && nano >= 0) usd += nano / 1e11;
    else if (u?.cost?.totalFromProvider === true && Number.isFinite(u.cost.total) && u.cost.total >= 0) {
      usd += u.cost.total;
    } else {
      const cost = valid && prompt + u.output > 0 ? estimate(reply, prompt) : undefined;
      if (cost === undefined) unpriced = true;
      else { usd += cost; estimated = true; }
    }
  }
  const parts = [missing === replies.length ? "tokens unavailable" : total + (missing ? " tokens (partial)" : " tokens")];
  if (!missing) parts.push(`↑${input} ↓${output}`);
  if (cached) parts.push(`${cached} cached`);
  const claudeAccount = subscription && replies.every(m => m.provider === "anthropic");
  if (claudeAccount) parts.push("Claude · extra usage possible");
  const plan = keyPlan(replies[0].provider);
  if (plan && replies.every(m => keyPlan(m.provider) === plan)) {
    parts.push(plan);
  } else if (replies.every(m => m.provider === "google-ai-ultra")) {
    parts.push("Google AI Ultra plan");
  } else if (!copilot && !claudeAccount && (subscription || replies[0].provider === "openai-codex")) {
    parts.push(replies[0].provider === "openai-codex" ? "ChatGPT plan" : "subscription");
  } else if (unpriced || !Number.isFinite(usd)) parts.push("cost unavailable");
  else {
    const dollars = usd > 0 && usd < 0.0001 ? "<$0.0001" : "$" + usd.toFixed(4);
    const credits = usd > 0 && usd < 0.0001 ? "<0.01" : (usd * 100).toFixed(2);
    parts.push((estimated ? "est. " : "") + (copilot ? `${credits} AI credits (${dollars} equiv.)` : dollars));
  }
  if (replies.length > 1) parts.push(`${replies.length} calls`);
  return parts.join(" · ");
}
