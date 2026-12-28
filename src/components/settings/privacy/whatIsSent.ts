/**
 * "O que é enviado" (FR-011-11): where each kind of content goes with the
 * current settings. No React, no IPC: unit-tested in whatIsSent.test.ts.
 */

import type { PostProcessProvider } from "@/bindings";

export type Destination =
  | { kind: "never" }
  /** The app only receives. */
  | { kind: "nothing" }
  | { kind: "off" }
  | { kind: "blocked" }
  | { kind: "local" }
  | { kind: "sent"; to: string; standIns?: string }
  | { kind: "checking" }
  | { kind: "unknown" };

type Provider = Pick<PostProcessProvider, "id" | "label" | "base_url">;

/** A text AI chosen for something, and whether it is ready to be used. */
export interface Service {
  provider: Provider | undefined;
  isReady: boolean;
  /** Who receives it instead when the sign-in of the provider expires. */
  standIns?: readonly Provider[];
}

/** Undefined while it is being read; null when it could not be read. */
type Reading<T> = T | null | undefined;

export interface SentInput {
  isOffline: boolean;
  dictation: Service;
  summary: Reading<Service>;
  assistant: Reading<Service>;
  /** Names of the connected services. */
  connections: Reading<readonly string[]>;
}

export const SENT_ITEMS = [
  "audio",
  "dictation",
  "summary",
  "assistant",
  "connections",
  "downloads",
] as const;
export type SentItem = (typeof SENT_ITEMS)[number];

const INSIDE_THE_SYSTEM = "apple_intelligence";
const THIS_COMPUTER = ["localhost", "127.0.0.1", "[::1]"];

function runsHere(provider: Provider): boolean {
  if (provider.id === INSIDE_THE_SYSTEM) return true;
  try {
    return THIS_COMPUTER.includes(new URL(provider.base_url).hostname);
  } catch {
    // Programs like Codex have no address: they send by themselves.
    return false;
  }
}

function destinationOf(
  service: Reading<Service>,
  isOffline: boolean,
): Destination {
  if (service === undefined) return { kind: "checking" };
  if (service === null) return { kind: "unknown" };
  const { provider, isReady, standIns = [] } = service;
  if (provider === undefined) return { kind: "off" };
  const isLocal = runsHere(provider);
  if (isOffline && !isLocal) return { kind: "blocked" };
  if (!isReady) return { kind: "off" };
  if (isLocal) return { kind: "local" };
  const outside = standIns.filter((standIn) => !runsHere(standIn));
  return outside.length === 0
    ? { kind: "sent", to: provider.label }
    : {
        kind: "sent",
        to: provider.label,
        standIns: outside.map((standIn) => standIn.label).join(", "),
      };
}

function connectionsDestination(input: SentInput): Destination {
  if (input.connections === undefined) return { kind: "checking" };
  if (input.connections === null) return { kind: "unknown" };
  if (input.connections.length === 0) return { kind: "off" };
  return input.isOffline
    ? { kind: "blocked" }
    : { kind: "sent", to: input.connections.join(", ") };
}

export function whatIsSent(input: SentInput): Record<SentItem, Destination> {
  return {
    audio: { kind: "never" },
    // Turned off by the user is off, with or without the network.
    dictation: input.dictation.isReady
      ? destinationOf(input.dictation, input.isOffline)
      : { kind: "off" },
    summary: destinationOf(input.summary, input.isOffline),
    assistant: destinationOf(input.assistant, input.isOffline),
    connections: connectionsDestination(input),
    downloads: { kind: "nothing" },
  };
}
