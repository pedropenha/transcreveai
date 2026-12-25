/**
 * Whether a provider address may be used (FR-011-06): HTTPS, or plain HTTP to
 * this same computer. Mirrors `llm::endpoint::validate_base_url`, which is the
 * check that counts; this one only lets the field explain the refusal.
 */
export const isAllowedBaseUrl = (value: string): boolean => {
  let url: URL;
  try {
    url = new URL(value.trim());
  } catch {
    return false;
  }
  if (url.protocol === "https:") return true;
  return url.protocol === "http:" && isLoopbackHost(url.hostname);
};

const isLoopbackHost = (hostname: string): boolean =>
  hostname === "localhost" ||
  hostname === "[::1]" ||
  /^127(\.\d{1,3}){3}$/.test(hostname);
