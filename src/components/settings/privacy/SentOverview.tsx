import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, type AppSettings, type Result } from "@/bindings";
import { useSettings } from "@/hooks/useSettings";
import { SettingsGroup } from "../../ui/SettingsGroup";
import {
  SENT_ITEMS,
  whatIsSent,
  type Destination,
  type SentInput,
} from "./whatIsSent";

type Services = Pick<SentInput, "summary" | "assistant" | "connections">;

const NOT_READ: Services = {
  summary: undefined,
  assistant: undefined,
  connections: undefined,
};

/** The answer of the core, or null when it could not say. */
async function answer<T>(call: Promise<Result<T, unknown>>): Promise<T | null> {
  try {
    const result = await call;
    if (result.status === "ok") return result.data;
    console.warn("What is sent is not fully known:", result.error);
  } catch (error) {
    console.warn("What is sent is not fully known:", error);
  }
  return null;
}

const providerOf = (settings: AppSettings | null, id: string | null) =>
  settings?.post_process_providers?.find((provider) => provider.id === id);

async function readServices(settings: AppSettings | null): Promise<Services> {
  const [summary, assistant, connections] = await Promise.all([
    answer(commands.llmSummaryStatus()),
    answer(commands.assistantGetState()),
    answer(commands.connectorListConnections()),
  ]);
  return {
    summary: summary && {
      provider: providerOf(settings, summary.provider_id),
      isReady: summary.enabled,
      standIns: summary.fallback_provider_ids.flatMap(
        (id) => providerOf(settings, id) ?? [],
      ),
    },
    assistant: assistant && {
      provider: providerOf(settings, assistant.providerId),
      isReady: assistant.providerReady,
    },
    connections:
      connections &&
      connections
        .filter(
          (connection) =>
            connection.enabled && connection.status !== "disconnected",
        )
        .map((connection) => connection.label),
  };
}

/** "O que é enviado" (FR-011-11), from the settings in use. */
export const SentOverview: React.FC = () => {
  const { t } = useTranslation();
  const { settings } = useSettings();
  const [read, setRead] = useState({ settings, services: NOT_READ });
  // An answer given for other settings may be the opposite of the truth now.
  const services = read.settings === settings ? read.services : NOT_READ;

  useEffect(() => {
    let isCurrent = true;
    void readServices(settings).then((next) => {
      if (isCurrent) setRead({ settings, services: next });
    });
    return () => {
      isCurrent = false;
    };
  }, [settings]);

  const sent = whatIsSent({
    isOffline: settings?.offline_mode ?? false,
    dictation: {
      provider: providerOf(
        settings,
        settings?.post_process_provider_id ?? null,
      ),
      isReady: settings?.post_process_enabled ?? false,
    },
    ...services,
  });
  const describe = (destination: Destination) => {
    if (destination.kind !== "sent") {
      return t(`settings.privacy.sent.destination.${destination.kind}`);
    }
    const { to, standIns } = destination;
    return standIns === undefined
      ? t("settings.privacy.sent.destination.sent", { to })
      : t("settings.privacy.sent.destination.sentOrStandIn", { to, standIns });
  };

  return (
    <SettingsGroup
      title={t("settings.privacy.sent.title")}
      description={t("settings.privacy.sent.description")}
    >
      <dl className="divide-y divide-mid-gray/20">
        {SENT_ITEMS.map((item) => (
          <div
            key={item}
            className="flex items-start justify-between gap-6 px-4 py-3 text-sm"
          >
            <dt className="min-w-0">
              <span className="block font-medium">
                {t(`settings.privacy.sent.items.${item}.title`)}
              </span>
              <span className="block text-text/70">
                {t(`settings.privacy.sent.items.${item}.description`)}
              </span>
            </dt>
            <dd
              className={`max-w-[45%] shrink-0 text-end ${
                sent[item].kind === "sent" ? "font-semibold" : "text-text/70"
              }`}
            >
              {describe(sent[item])}
            </dd>
          </div>
        ))}
      </dl>
    </SettingsGroup>
  );
};
