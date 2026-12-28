import assert from "node:assert/strict";
import { isAllowedBaseUrl } from "./baseUrl";

// AC-011-06: the same cases as `llm/endpoint.rs`.
for (const allowed of [
  "https://api.openai.com/v1",
  " https://api.openai.com/v1 ",
  "http://localhost:11434/v1",
  "http://LOCALHOST:11434/v1",
  "http://127.0.0.1:8080",
  "http://[::1]:8080/v1",
]) {
  assert.equal(isAllowedBaseUrl(allowed), true, allowed);
}

for (const refused of [
  "http://api.exemplo.com",
  "http://192.168.0.10:11434/v1",
  "http://localhost.exemplo.com/v1",
  "http://localhost@exemplo.com/v1",
  "http://127.0.0.1.exemplo.com",
  "ftp://exemplo.com",
  "api.openai.com/v1",
  "",
]) {
  assert.equal(isAllowedBaseUrl(refused), false, refused);
}

console.log("baseUrl: all assertions passed");
