import React from "react";
import { useTranslation } from "react-i18next";
import { Dropdown } from "../ui/Dropdown";
import { SettingContainer } from "../ui/SettingContainer";
import { useSettings } from "../../hooks/useSettings";
import type { InsertionSpacing } from "@/bindings";

interface InsertionSpacingProps {
  descriptionMode?: "inline" | "tooltip";
  grouped?: boolean;
}

export const InsertionSpacingSetting: React.FC<InsertionSpacingProps> =
  React.memo(({ descriptionMode = "tooltip", grouped = false }) => {
    const { t } = useTranslation();
    const { getSetting, updateSetting, isUpdating } = useSettings();

    const options: { value: InsertionSpacing; label: string }[] = [
      {
        value: "smart",
        label: t("settings.advanced.insertionSpacing.options.smart"),
      },
      {
        value: "always_trailing",
        label: t("settings.advanced.insertionSpacing.options.alwaysTrailing"),
      },
      {
        value: "none",
        label: t("settings.advanced.insertionSpacing.options.none"),
      },
    ];

    return (
      <SettingContainer
        title={t("settings.advanced.insertionSpacing.title")}
        description={t("settings.advanced.insertionSpacing.description")}
        descriptionMode={descriptionMode}
        grouped={grouped}
      >
        <Dropdown
          options={options}
          selectedValue={getSetting("insertion_spacing") ?? "smart"}
          onSelect={(value) =>
            updateSetting("insertion_spacing", value as InsertionSpacing)
          }
          disabled={isUpdating("insertion_spacing")}
        />
      </SettingContainer>
    );
  });
