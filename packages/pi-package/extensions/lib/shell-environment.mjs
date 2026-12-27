// Keep model credentials out of OPPi shell jobs. The catalog test covers new aliases.
const credentials = new Set([
  "AWS_BEARER_TOKEN_BEDROCK", "AWS_ACCESS_KEY_ID", "AWS_SECRET_ACCESS_KEY",
  "GOOGLE_APPLICATION_CREDENTIALS", "SCW_SECRET_KEY", "SNOWFLAKE_PAT", "ABLIT_KEY",
  "OPPI_WINDOWS_SANDBOX_PASSWORD", "OPPI_HOPPI_SYNC_PASSPHRASE",
]);

export function shellEnvironment(env = process.env) {
  return Object.fromEntries(Object.entries(env).filter(([name]) =>
    !credentials.has(name.toUpperCase()) && !/_(?:API_KEY|SUBSCRIPTION_KEY|TOKEN|TOKEN_FILE|CLIENT_SECRET)$/i.test(name)
  ));
}
