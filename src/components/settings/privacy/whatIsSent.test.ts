import assert from "node:assert/strict";
import { whatIsSent, type SentInput, type Service } from "./whatIsSent";

const service = (over: Partial<Service> = {}): Service => ({
  provider: {
    id: "openai",
    label: "OpenAI",
    base_url: "https://api.openai.com/v1",
  },
  isReady: true,
  ...over,
});
const OFF = service({ isReady: false });

const input = (over: Partial<SentInput> = {}): SentInput => ({
  isOffline: false,
  dictation: OFF,
  summary: OFF,
  assistant: OFF,
  connections: [],
  ...over,
});

// Out of the box nothing leaves the computer.
assert.deepEqual(whatIsSent(input()), {
  audio: { kind: "never" },
  dictation: { kind: "off" },
  summary: { kind: "off" },
  assistant: { kind: "off" },
  connections: { kind: "off" },
  downloads: { kind: "nothing" },
});

// Each thing turned on names who receives it.
{
  const codex = service({
    provider: { id: "cli_agent/codex", label: "Codex", base_url: "" },
  });
  const sent = whatIsSent(
    input({
      dictation: service(),
      summary: codex,
      assistant: codex,
      connections: ["Notion", "Azure DevOps"],
    }),
  );
  assert.deepEqual(sent.dictation, { kind: "sent", to: "OpenAI" });
  assert.deepEqual(sent.summary, { kind: "sent", to: "Codex" });
  assert.deepEqual(sent.assistant, { kind: "sent", to: "Codex" });
  assert.deepEqual(sent.connections, {
    kind: "sent",
    to: "Notion, Azure DevOps",
  });
}

// Who takes over when the sign-in expires receives it too, so it is named.
{
  const claude = service({
    provider: {
      id: "cli_agent/claude_code",
      label: "Claude Code",
      base_url: "cli-agent://claude",
    },
    standIns: [
      {
        id: "custom",
        label: "Custom",
        base_url: "http://localhost:11434/v1",
      },
      {
        id: "openai",
        label: "OpenAI",
        base_url: "https://api.openai.com/v1",
      },
    ],
  });
  assert.deepEqual(whatIsSent(input({ summary: claude })).summary, {
    kind: "sent",
    to: "Claude Code",
    standIns: "OpenAI",
  });
}

// A server on this computer receives it, and nobody else, offline too.
for (const base_url of [
  "http://localhost:11434/v1",
  "http://127.0.0.1:1234/v1",
  "http://[::1]:8080/v1",
]) {
  const local = service({
    provider: { id: "custom", label: "Custom", base_url },
  });
  for (const isOffline of [false, true]) {
    assert.deepEqual(whatIsSent(input({ isOffline, summary: local })).summary, {
      kind: "local",
    });
  }
}
{
  const lookalike = service({
    provider: {
      id: "custom",
      label: "Custom",
      base_url: "https://localhost.example.com/v1",
    },
  });
  assert.equal(whatIsSent(input({ summary: lookalike })).summary.kind, "sent");
}

// Offline mode blocks what was chosen; what is off stays off.
{
  const sent = whatIsSent(
    input({
      isOffline: true,
      dictation: service(),
      // The core says "not ready" while offline.
      summary: OFF,
      assistant: service({ provider: undefined }),
      connections: ["Notion"],
    }),
  );
  assert.equal(sent.dictation.kind, "blocked");
  assert.equal(sent.summary.kind, "blocked");
  assert.equal(sent.assistant.kind, "off");
  assert.equal(sent.connections.kind, "blocked");
  assert.equal(whatIsSent(input({ isOffline: true })).dictation.kind, "off");
}

// Apple Intelligence is part of the system: it works offline too.
{
  const apple = service({
    provider: {
      id: "apple_intelligence",
      label: "Apple Intelligence",
      base_url: "apple-intelligence://local",
    },
  });
  const sent = whatIsSent(input({ isOffline: true, dictation: apple }));
  assert.deepEqual(sent.dictation, { kind: "local" });
}

// What could not be read is never shown as safe.
{
  const sent = whatIsSent(
    input({ summary: null, assistant: null, connections: null }),
  );
  assert.equal(sent.summary.kind, "unknown");
  assert.equal(sent.assistant.kind, "unknown");
  assert.equal(sent.connections.kind, "unknown");
}

// Nor what is still being read.
{
  const sent = whatIsSent(
    input({
      summary: undefined,
      assistant: undefined,
      connections: undefined,
    }),
  );
  assert.equal(sent.summary.kind, "checking");
  assert.equal(sent.assistant.kind, "checking");
  assert.equal(sent.connections.kind, "checking");
}

console.log("whatIsSent tests passed");
