import React from "react";
import { useTranslation } from "react-i18next";
import type { AppSettings, ToastPosition } from "@/bindings";
import { useSettings } from "@/hooks/useSettings";
import { Dropdown } from "../../ui/Dropdown";
import { SettingContainer } from "../../ui/SettingContainer";
import { SettingsGroup } from "../../ui/SettingsGroup";
import { ToggleSwitch } from "../../ui/ToggleSwitch";
import { RulesByApp } from "./RulesByApp";

/** FR-009-08: the options of `MEETING_LIMIT_OPTIONS_MIN` in the core. */
const LENGTH_LIMITS_MIN = [30, 60, 120, 180, 240];
const DEFAULT_LENGTH_LIMIT_MIN = 120;
const TOAST_POSITIONS: readonly ToastPosition[] = [
  "above_flowbar",
  "bottom_right",
];

/** Boolean settings of this page and their value before one is stored. */
const SWITCHES = {
  meeting_detection_enabled: true,
  detect_any_call_enabled: false,
  meeting_auto_start: false,
  meeting_auto_stop: true,
  meeting_toast_sound: false,
  meeting_silence_checkin_enabled: true,
  meeting_live_transcript_enabled: true,
  meeting_consent_reminder: true,
} as const satisfies Partial<Record<keyof AppSettings, boolean>>;

const Switch: React.FC<{
  setting: keyof typeof SWITCHES;
  isDisabled?: boolean;
}> = ({ setting, isDisabled = false }) => {
  const { t } = useTranslation();
  const { settings, updateSetting, isUpdating } = useSettings();
  return (
    <ToggleSwitch
      checked={settings?.[setting] ?? SWITCHES[setting]}
      onChange={(isOn) => void updateSetting(setting, isOn)}
      isUpdating={isUpdating(setting)}
      disabled={isDisabled}
      label={t(`settings.meetingSettings.${setting}.title`)}
      description={t(`settings.meetingSettings.${setting}.description`)}
      grouped
    />
  );
};

/** Reuniões (FR-010-27): detection, recording and the rules by app. */
export const MeetingSettings: React.FC = () => {
  const { t } = useTranslation();
  const { settings, updateSetting, isUpdating } = useSettings();
  const isDetectionOff = settings?.meeting_detection_enabled === false;

  return (
    <div className="st-stack">
      <SettingsGroup title={t("settings.meetingSettings.groups.detection")}>
        <Switch setting="meeting_detection_enabled" />
        <Switch setting="detect_any_call_enabled" isDisabled={isDetectionOff} />
        <Switch setting="meeting_auto_start" isDisabled={isDetectionOff} />
        <Switch setting="meeting_auto_stop" isDisabled={isDetectionOff} />
        <SettingContainer
          title={t("settings.meetingSettings.meeting_toast_position.title")}
          description={t(
            "settings.meetingSettings.meeting_toast_position.description",
          )}
          grouped
        >
          {/* Also places the notices of a recording started by hand. */}
          <Dropdown
            label={t("settings.meetingSettings.meeting_toast_position.title")}
            options={TOAST_POSITIONS.map((value) => ({
              value,
              label: t(
                `settings.meetingSettings.meeting_toast_position.options.${value}`,
              ),
            }))}
            selectedValue={settings?.meeting_toast_position ?? "above_flowbar"}
            onSelect={(value) =>
              void updateSetting(
                "meeting_toast_position",
                value as ToastPosition,
              )
            }
            disabled={isUpdating("meeting_toast_position")}
          />
        </SettingContainer>
        <Switch setting="meeting_toast_sound" isDisabled={isDetectionOff} />
      </SettingsGroup>

      <SettingsGroup title={t("settings.meetingSettings.groups.recording")}>
        <SettingContainer
          title={t("settings.meetingSettings.meeting_max_minutes.title")}
          description={t(
            "settings.meetingSettings.meeting_max_minutes.description",
          )}
          grouped
        >
          <Dropdown
            label={t("settings.meetingSettings.meeting_max_minutes.title")}
            options={LENGTH_LIMITS_MIN.map((minutes) => ({
              value: String(minutes),
              label:
                minutes < 60
                  ? t("settings.meetingSettings.meeting_max_minutes.minutes", {
                      value: minutes,
                    })
                  : t("settings.meetingSettings.meeting_max_minutes.hours", {
                      count: minutes / 60,
                    }),
            }))}
            selectedValue={String(
              settings?.meeting_max_minutes ?? DEFAULT_LENGTH_LIMIT_MIN,
            )}
            onSelect={(value) =>
              void updateSetting("meeting_max_minutes", Number(value))
            }
            disabled={isUpdating("meeting_max_minutes")}
          />
        </SettingContainer>
        <Switch setting="meeting_silence_checkin_enabled" />
        <Switch setting="meeting_live_transcript_enabled" />
        <Switch setting="meeting_consent_reminder" />
      </SettingsGroup>

      <RulesByApp
        startsByItself={
          !isDetectionOff && settings?.meeting_auto_start === true
        }
      />
    </div>
  );
};
