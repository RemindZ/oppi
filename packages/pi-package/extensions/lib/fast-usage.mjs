import { readFileSync } from "node:fs";

// The Windows app embeds this same file. Pricing never decides eligibility.
const rates = JSON.parse(readFileSync(new URL("./fast-rates.json", import.meta.url), "utf8"));
export const fastPricing = rates.source;

export function fastUsage(model, planType, now = Date.now()) {
  const included = rates.included[model];
  if (typeof included !== "number") return "Fast usage is unverified for this model. Check OpenAI pricing before enabling it.";
  const plan = planType?.trim().toLowerCase().replaceAll("-", "_");
  const offer = now < rates.business.expiresAtMs;
  if (offer && ["business", "business_standard", "business_premium"].includes(plan)) {
    return `Fast uses 1× plan allowance or 1× credits on ChatGPT Business through ${rates.business.through}, the same as Standard.`;
  }
  const unknown = offer && !["plus", "pro", "enterprise", "edu"].includes(plan);
  const note = unknown ? ` Business stays at 1× through ${rates.business.through}.` : "";
  return `Fast ${unknown ? "normally " : ""}uses ${included}× plan allowance or ${rates.creditMultiplier}× credits. If Standard uses 1% of a limit, the same work on Fast uses about ${included}%. If you pay with credits, 10 becomes ${10 * rates.creditMultiplier}.${note}`;
}
