import React from "react";
import { useTranslation } from "react-i18next";
import { useSettings } from "@/hooks/useSettings";
import { ToggleSwitch } from "../../ui/ToggleSwitch";

/** Offline mode (FR-011-08), also in the tray menu. */
export const OfflineMode: React.FC = () => {
  const { t } = useTranslation();
  const { settings, updateSetting, isUpdating } = useSettings();
  return (
    <ToggleSwitch
      checked={settings?.offline_mode ?? false}
      onChange={(isOffline) => void updateSetting("offline_mode", isOffline)}
      isUpdating={isUpdating("offline_mode")}
      label={t("settings.privacy.offline.title")}
      description={t("settings.privacy.offline.description")}
      descriptionMode="inline"
      grouped
    />
  );
};
