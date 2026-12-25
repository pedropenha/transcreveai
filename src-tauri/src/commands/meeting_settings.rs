//! Meeting preferences of the settings screen (FR-008-15, FR-008-11,
//! FR-009-02/08/09/15). Each one takes effect without a restart: the detector
//! reads the settings on every tick and a recording reads them when it starts.

use serde::Deserialize;
use specta::Type;
use tauri::{AppHandle, Emitter};

use super::{CommandError, CommandErrorCode, CommandResult};
use crate::meeting::session::MEETING_LIMIT_OPTIONS_MIN;
use crate::settings::{get_settings, write_settings, AppSettings, ToastPosition};

/// The preferences to change; an absent one stays as it is.
#[derive(Clone, Copy, Debug, Default, Deserialize, Type)]
pub struct MeetingSettingsPatch {
    #[serde(default)]
    pub meeting_detection_enabled: Option<bool>,
    #[serde(default)]
    pub detect_any_call_enabled: Option<bool>,
    #[serde(default)]
    pub meeting_auto_start: Option<bool>,
    #[serde(default)]
    pub meeting_auto_stop: Option<bool>,
    #[serde(default)]
    pub meeting_toast_position: Option<ToastPosition>,
    #[serde(default)]
    pub meeting_toast_sound: Option<bool>,
    #[serde(default)]
    pub meeting_max_minutes: Option<u64>,
    #[serde(default)]
    pub meeting_silence_checkin_enabled: Option<bool>,
    #[serde(default)]
    pub meeting_live_transcript_enabled: Option<bool>,
    #[serde(default)]
    pub meeting_consent_reminder: Option<bool>,
}

fn apply(settings: AppSettings, patch: MeetingSettingsPatch) -> CommandResult<AppSettings> {
    let is_limit_known = patch
        .meeting_max_minutes
        .is_none_or(|minutes| MEETING_LIMIT_OPTIONS_MIN.contains(&minutes));
    if !is_limit_known {
        return Err(CommandError::new(
            CommandErrorCode::InvalidInput,
            "The meeting length limit is not one of the options",
        ));
    }
    Ok(AppSettings {
        meeting_detection_enabled: patch
            .meeting_detection_enabled
            .unwrap_or(settings.meeting_detection_enabled),
        detect_any_call_enabled: patch
            .detect_any_call_enabled
            .unwrap_or(settings.detect_any_call_enabled),
        meeting_auto_start: patch
            .meeting_auto_start
            .unwrap_or(settings.meeting_auto_start),
        meeting_auto_stop: patch
            .meeting_auto_stop
            .unwrap_or(settings.meeting_auto_stop),
        meeting_toast_position: patch
            .meeting_toast_position
            .unwrap_or(settings.meeting_toast_position),
        meeting_toast_sound: patch
            .meeting_toast_sound
            .unwrap_or(settings.meeting_toast_sound),
        meeting_max_minutes: patch
            .meeting_max_minutes
            .unwrap_or(settings.meeting_max_minutes),
        meeting_silence_checkin_enabled: patch
            .meeting_silence_checkin_enabled
            .unwrap_or(settings.meeting_silence_checkin_enabled),
        meeting_live_transcript_enabled: patch
            .meeting_live_transcript_enabled
            .unwrap_or(settings.meeting_live_transcript_enabled),
        meeting_consent_reminder: patch
            .meeting_consent_reminder
            .unwrap_or(settings.meeting_consent_reminder),
        ..settings
    })
}

#[tauri::command]
#[specta::specta]
pub fn meeting_settings_update(app: AppHandle, patch: MeetingSettingsPatch) -> CommandResult<()> {
    write_settings(&app, apply(get_settings(&app), patch)?);
    let payload = serde_json::json!({ "setting": "meeting" });
    if let Err(e) = app.emit("settings-changed", payload) {
        log::warn!("Failed to emit settings-changed: {e}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::get_default_settings;

    #[test]
    fn changes_only_what_the_patch_carries() {
        let before = get_default_settings();
        let after = apply(
            before.clone(),
            MeetingSettingsPatch {
                meeting_auto_start: Some(true),
                meeting_max_minutes: Some(240),
                meeting_toast_position: Some(ToastPosition::BottomRight),
                ..MeetingSettingsPatch::default()
            },
        )
        .expect("valid patch");

        assert!(after.meeting_auto_start);
        assert_eq!(after.meeting_max_minutes, 240);
        assert_eq!(after.meeting_toast_position, ToastPosition::BottomRight);
        assert_eq!(
            after.meeting_detection_enabled,
            before.meeting_detection_enabled
        );
        assert_eq!(after.meeting_auto_stop, before.meeting_auto_stop);
        assert_eq!(after.app_language, before.app_language);
    }

    #[test]
    fn every_switch_reaches_its_setting() {
        let off = apply(
            get_default_settings(),
            MeetingSettingsPatch {
                meeting_detection_enabled: Some(false),
                detect_any_call_enabled: Some(false),
                meeting_auto_start: Some(false),
                meeting_auto_stop: Some(false),
                meeting_toast_sound: Some(false),
                meeting_silence_checkin_enabled: Some(false),
                meeting_live_transcript_enabled: Some(false),
                meeting_consent_reminder: Some(false),
                ..MeetingSettingsPatch::default()
            },
        )
        .expect("valid patch");
        let switches = [
            off.meeting_detection_enabled,
            off.detect_any_call_enabled,
            off.meeting_auto_start,
            off.meeting_auto_stop,
            off.meeting_toast_sound,
            off.meeting_silence_checkin_enabled,
            off.meeting_live_transcript_enabled,
            off.meeting_consent_reminder,
        ];
        assert!(switches.iter().all(|is_on| !is_on));
    }

    #[test]
    fn refuses_a_length_that_is_not_an_option() {
        let patch = MeetingSettingsPatch {
            meeting_max_minutes: Some(45),
            ..MeetingSettingsPatch::default()
        };
        let error = apply(get_default_settings(), patch).expect_err("must refuse");
        assert_eq!(error.code, CommandErrorCode::InvalidInput);
    }
}
