use crate::input::{self, EnigoState};
use crate::insertion::{
    self, ClipboardOnlyWarning, InsertionContext, InsertionPlan, InsertionReport, InsertionStatus,
};
use crate::insertion_spacing;
#[cfg(target_os = "linux")]
use crate::settings::TypingTool;
use crate::settings::{
    get_settings, AppSettings, AutoSubmitKey, ClipboardHandling, InsertionSpacing, NewlineMode,
    PasteMethod,
};
use enigo::{Direction, Enigo, Key, Keyboard};
use log::info;
use std::process::Command;
#[cfg(target_os = "linux")]
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_clipboard_manager::ClipboardExt;

#[cfg(target_os = "linux")]
use crate::utils::{is_gnome_wayland, is_kde_wayland, is_wayland};

fn with_enigo<T>(
    app_handle: &AppHandle,
    f: impl FnOnce(&mut Enigo) -> Result<T, String>,
) -> Result<T, String> {
    let enigo_state = app_handle
        .try_state::<EnigoState>()
        .ok_or("Enigo state not initialized")?;
    let mut enigo = enigo_state
        .0
        .lock()
        .map_err(|e| format!("Failed to lock Enigo: {}", e))?;
    f(&mut enigo)
}

fn write_text_to_clipboard(app_handle: &AppHandle, text: &str) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    if is_wayland() && is_wl_copy_available() {
        info!("Using wl-copy for clipboard write on Wayland");
        return write_clipboard_via_wl_copy(text);
    }

    app_handle
        .clipboard()
        .write_text(text)
        .map_err(|e| format!("Failed to write to clipboard: {}", e))
}

fn finish_clipboard_paste(
    paste_result: Result<(), String>,
    paste_delay_after_ms: u64,
    restore_clipboard: impl FnOnce(),
) -> Result<(), String> {
    std::thread::sleep(Duration::from_millis(paste_delay_after_ms));
    restore_clipboard();
    paste_result
}

/// Pastes text using the clipboard: saves current content, writes text, sends paste keystroke, restores clipboard.
fn paste_via_clipboard(
    text: &str,
    app_handle: &AppHandle,
    paste_method: &PasteMethod,
    paste_delay_ms: u64,
    paste_delay_after_ms: u64,
    can_deliver: Option<&dyn Fn() -> Result<(), String>>,
) -> Result<(), String> {
    let clipboard = app_handle.clipboard();
    let saved_text = clipboard.read_text().ok().filter(|t| !t.is_empty());
    // Only probe for an image when there is no text to restore. Text is by far the
    // common case, and reading an image decodes the full bitmap, so this keeps the
    // text path exactly as cheap as it was before.
    let saved_image = if saved_text.is_none() {
        clipboard.read_image().ok().map(|image| image.to_owned())
    } else {
        None
    };

    // Check before writing and again after the configured paste delay.
    check_delivery(can_deliver)?;
    // Write text to clipboard first
    write_text_to_clipboard(app_handle, text)?;

    std::thread::sleep(Duration::from_millis(paste_delay_ms));

    // Capture key injection errors so the original clipboard is restored before
    // propagating them to the caller.
    let paste_result = (|| -> Result<(), String> {
        check_delivery(can_deliver)?;
        if let Some(guard) = can_deliver {
            return with_enigo(app_handle, |enigo| match paste_method {
                PasteMethod::CtrlV => input::send_paste_ctrl_v_guarded(enigo, 100, guard),
                PasteMethod::CtrlShiftV => {
                    input::send_paste_ctrl_shift_v_guarded(enigo, 100, guard)
                }
                PasteMethod::ShiftInsert => {
                    input::send_paste_shift_insert_guarded(enigo, 100, guard)
                }
                _ => Err("Invalid paste method for clipboard paste".into()),
            });
        }
        // Send paste key combo
        #[cfg(target_os = "linux")]
        let key_combo_sent = try_send_key_combo_linux(paste_method)?;

        #[cfg(not(target_os = "linux"))]
        let key_combo_sent = false;

        // Fall back to enigo if no native tool handled it
        if !key_combo_sent {
            with_enigo(app_handle, |enigo| match paste_method {
                // The legacy path cannot detect a mistimed chord, so it keeps the
                // conservative 100ms modifier hold.
                PasteMethod::CtrlV => input::send_paste_ctrl_v(enigo, 100),
                PasteMethod::CtrlShiftV => input::send_paste_ctrl_shift_v(enigo, 100),
                PasteMethod::ShiftInsert => input::send_paste_shift_insert(enigo, 100),
                _ => Err("Invalid paste method for clipboard paste".into()),
            })?;
        }

        Ok(())
    })();

    finish_clipboard_paste(paste_result, paste_delay_after_ms, || {
        // Restore original clipboard content even when key injection failed.
        // Text takes priority so this path stays identical to the previous behavior;
        // an image is only restored when the clipboard held no text at all, which is
        // the case that used to silently wipe screenshots.
        if let Some(clipboard_content) = saved_text {
            let _ = write_text_to_clipboard(app_handle, &clipboard_content);
        } else if let Some(image) = saved_image {
            info!("Restoring image to clipboard");
            let _ = clipboard.write_image(&image);
        } else {
            // Nothing was there to begin with — don't leave the transcription behind.
            let _ = clipboard.clear();
        }
    })
}

/// Attempts to send a key combination using Linux-native tools.
/// Returns `Ok(true)` if a native tool handled it, `Ok(false)` to fall back to enigo.
#[cfg(target_os = "linux")]
fn try_send_key_combo_linux(paste_method: &PasteMethod) -> Result<bool, String> {
    if is_wayland() {
        // Wayland: prefer wtype (but not on KDE or GNOME), then dotool, then ydotool
        // Note: wtype doesn't work on KDE (no zwp_virtual_keyboard_manager_v1 support)
        // or on GNOME/Mutter (same reason — Mutter deliberately does not implement
        // the virtual-keyboard-v1 protocol).
        if !is_kde_wayland() && !is_gnome_wayland() && is_wtype_available() {
            info!("Using wtype for key combo");
            send_key_combo_via_wtype(paste_method)?;
            return Ok(true);
        }
        if is_dotool_available() {
            info!("Using dotool for key combo");
            send_key_combo_via_dotool(paste_method)?;
            return Ok(true);
        }
        if is_ydotool_available() {
            info!("Using ydotool for key combo");
            send_key_combo_via_ydotool(paste_method)?;
            return Ok(true);
        }
    } else {
        // X11: prefer xdotool, then ydotool
        if is_xdotool_available() {
            info!("Using xdotool for key combo");
            send_key_combo_via_xdotool(paste_method)?;
            return Ok(true);
        }
        if is_ydotool_available() {
            info!("Using ydotool for key combo");
            send_key_combo_via_ydotool(paste_method)?;
            return Ok(true);
        }
    }

    Ok(false)
}

/// Attempts to type text directly using Linux-native tools.
/// Returns `Ok(true)` if a native tool handled it, `Ok(false)` to fall back to enigo.
#[cfg(target_os = "linux")]
fn try_direct_typing_linux(text: &str, preferred_tool: TypingTool) -> Result<bool, String> {
    // If user specified a tool, try only that one
    if preferred_tool != TypingTool::Auto {
        return match preferred_tool {
            TypingTool::Wtype if is_wtype_available() => {
                info!("Using user-specified wtype");
                type_text_via_wtype(text)?;
                Ok(true)
            }
            TypingTool::Kwtype if is_kwtype_available() => {
                info!("Using user-specified kwtype");
                type_text_via_kwtype(text)?;
                Ok(true)
            }
            TypingTool::Dotool if is_dotool_available() => {
                info!("Using user-specified dotool");
                type_text_via_dotool(text)?;
                Ok(true)
            }
            TypingTool::Ydotool if is_ydotool_available() => {
                info!("Using user-specified ydotool");
                type_text_via_ydotool(text)?;
                Ok(true)
            }
            TypingTool::Xdotool if is_xdotool_available() => {
                info!("Using user-specified xdotool");
                type_text_via_xdotool(text)?;
                Ok(true)
            }
            _ => Err(format!(
                "Typing tool {:?} is not available on this system",
                preferred_tool
            )),
        };
    }

    // Auto mode - existing fallback chain
    if is_wayland() {
        // KDE Wayland: prefer kwtype (uses KDE Fake Input protocol, supports umlauts)
        if is_kde_wayland() && is_kwtype_available() {
            info!("Using kwtype for direct text input on KDE Wayland");
            type_text_via_kwtype(text)?;
            return Ok(true);
        }
        // Wayland: prefer wtype, then dotool, then ydotool
        // Note: wtype doesn't work on KDE (no zwp_virtual_keyboard_manager_v1 support)
        // or on GNOME/Mutter (same reason — Mutter deliberately does not implement
        // the virtual-keyboard-v1 protocol).
        if !is_kde_wayland() && !is_gnome_wayland() && is_wtype_available() {
            info!("Using wtype for direct text input");
            type_text_via_wtype(text)?;
            return Ok(true);
        }
        if is_dotool_available() {
            info!("Using dotool for direct text input");
            type_text_via_dotool(text)?;
            return Ok(true);
        }
        if is_ydotool_available() {
            info!("Using ydotool for direct text input");
            type_text_via_ydotool(text)?;
            return Ok(true);
        }
    } else {
        // X11: prefer xdotool, then ydotool
        if is_xdotool_available() {
            info!("Using xdotool for direct text input");
            type_text_via_xdotool(text)?;
            return Ok(true);
        }
        if is_ydotool_available() {
            info!("Using ydotool for direct text input");
            type_text_via_ydotool(text)?;
            return Ok(true);
        }
    }

    Ok(false)
}

/// Returns the list of available typing tools on this system.
/// Always includes "auto" as the first entry.
#[cfg(target_os = "linux")]
pub fn get_available_typing_tools() -> Vec<String> {
    let mut tools = vec!["auto".to_string()];
    if is_wtype_available() {
        tools.push("wtype".to_string());
    }
    if is_kwtype_available() {
        tools.push("kwtype".to_string());
    }
    if is_dotool_available() {
        tools.push("dotool".to_string());
    }
    if is_ydotool_available() {
        tools.push("ydotool".to_string());
    }
    if is_xdotool_available() {
        tools.push("xdotool".to_string());
    }
    tools
}

/// Check if wtype is available (Wayland text input tool)
#[cfg(target_os = "linux")]
fn is_wtype_available() -> bool {
    Command::new("which")
        .arg("wtype")
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false)
}

/// Check if dotool is available (another Wayland text input tool)
#[cfg(target_os = "linux")]
fn is_dotool_available() -> bool {
    Command::new("which")
        .arg("dotool")
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false)
}

#[cfg(target_os = "linux")]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum YdotoolKeySyntax {
    Symbolic,
    RawKeycodes,
}

#[cfg(target_os = "linux")]
const YDOTOOL_UNKNOWN_HELP_FALLBACK: YdotoolKeySyntax = YdotoolKeySyntax::RawKeycodes;

#[cfg(target_os = "linux")]
static YDOTOOL_KEY_SYNTAX: OnceLock<YdotoolKeySyntax> = OnceLock::new();

/// Classifies `ydotool key --help` output without relying on version or distro metadata.
#[cfg(target_os = "linux")]
fn classify_ydotool_key_syntax(help: &str) -> Option<YdotoolKeySyntax> {
    let help = help.to_ascii_lowercase();

    // Check modern markers first in case a future help message mentions the legacy syntax.
    if help.contains("syntax: <keycode>:<pressed>")
        || help.contains("[keycodes]")
        || help.contains("using raw keycodes")
    {
        Some(YdotoolKeySyntax::RawKeycodes)
    } else if help.contains("separated by plus (+)")
        || (help.contains("<key sequence>") && help.contains("alt+r"))
    {
        Some(YdotoolKeySyntax::Symbolic)
    } else {
        None
    }
}

/// Detects and caches a recognized ydotool key syntax. Unknown or failed probes are not cached,
/// allowing a transient daemon or PATH problem to recover on a later paste attempt.
#[cfg(target_os = "linux")]
fn detect_ydotool_key_syntax() -> YdotoolKeySyntax {
    if let Some(syntax) = YDOTOOL_KEY_SYNTAX.get() {
        return *syntax;
    }

    match Command::new("ydotool").args(["key", "--help"]).output() {
        Ok(output) => {
            // ydotool 0.x writes help to stderr and its exit status varies by build.
            let mut help = String::from_utf8_lossy(&output.stdout).into_owned();
            if !help.is_empty() && !output.stderr.is_empty() {
                help.push('\n');
            }
            help.push_str(&String::from_utf8_lossy(&output.stderr));

            if let Some(syntax) = classify_ydotool_key_syntax(&help) {
                *YDOTOOL_KEY_SYNTAX.get_or_init(|| {
                    info!("Detected ydotool key syntax: {:?}", syntax);
                    syntax
                })
            } else {
                // Preserve Handy's existing behavior and compatibility with current ydotool.
                log::warn!(
                    "Could not recognize ydotool key --help output (exit status {:?}); using raw-keycode syntax",
                    output.status.code()
                );
                YDOTOOL_UNKNOWN_HELP_FALLBACK
            }
        }
        Err(error) => {
            log::warn!(
                "Could not query ydotool key syntax: {}; using raw-keycode syntax",
                error
            );
            YDOTOOL_UNKNOWN_HELP_FALLBACK
        }
    }
}

/// Check if ydotool is available (uinput-based, works on both Wayland and X11)
#[cfg(target_os = "linux")]
fn is_ydotool_available() -> bool {
    Command::new("which")
        .arg("ydotool")
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false)
}

#[cfg(target_os = "linux")]
fn is_xdotool_available() -> bool {
    Command::new("which")
        .arg("xdotool")
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false)
}

/// Check if kwtype is available (KDE Wayland virtual keyboard input tool)
#[cfg(target_os = "linux")]
fn is_kwtype_available() -> bool {
    Command::new("which")
        .arg("kwtype")
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false)
}

/// Check if wl-copy is available (Wayland clipboard tool)
#[cfg(target_os = "linux")]
fn is_wl_copy_available() -> bool {
    Command::new("which")
        .arg("wl-copy")
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false)
}

/// Type text directly via wtype on Wayland.
#[cfg(target_os = "linux")]
fn type_text_via_wtype(text: &str) -> Result<(), String> {
    let output = Command::new("wtype")
        .arg("--") // Protect against text starting with -
        .arg(text)
        .output()
        .map_err(|e| format!("Failed to execute wtype: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("wtype failed: {}", stderr));
    }

    Ok(())
}

/// Type text directly via xdotool on X11.
#[cfg(target_os = "linux")]
fn type_text_via_xdotool(text: &str) -> Result<(), String> {
    let output = Command::new("xdotool")
        .arg("type")
        .arg("--clearmodifiers")
        .arg("--")
        .arg(text)
        .output()
        .map_err(|e| format!("Failed to execute xdotool: {}", e))?;

    // `--clearmodifiers` restores the modifiers that were held when xdotool
    // started. If the user releases one while xdotool is typing, that synthetic
    // restore can leave the modifier latched on the XTEST keyboard (#1817).
    // Release both sides of Handy's supported push-style modifiers to clear any
    // stale restore. Lock keys are intentionally excluded because key events
    // toggle them.
    //
    // The release is unconditional, so it can make a modifier that is still
    // physically held appear released until the next physical event. This is
    // preferable to leaving a synthetic modifier latched system-wide.
    //
    // Clean up before checking the typing status because xdotool may have
    // changed modifier state before returning an error. Cleanup remains
    // best-effort because the text may already have been partially or fully
    // typed, but failures are logged so they can be diagnosed.
    match Command::new("xdotool")
        .arg("keyup")
        .args([
            "Control_L",
            "Control_R",
            "Shift_L",
            "Shift_R",
            "Alt_L",
            "Alt_R",
            "Super_L",
            "Super_R",
        ])
        .output()
    {
        Ok(cleanup_output) if !cleanup_output.status.success() => {
            let stderr = String::from_utf8_lossy(&cleanup_output.stderr);
            log::warn!(
                "xdotool modifier cleanup failed with status {:?}: {}",
                cleanup_output.status.code(),
                stderr.trim()
            );
        }
        Err(error) => log::warn!("Failed to execute xdotool modifier cleanup: {}", error),
        _ => {}
    }

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("xdotool failed: {}", stderr));
    }

    Ok(())
}

/// Type text directly via dotool (works on both Wayland and X11 via uinput).
#[cfg(target_os = "linux")]
fn type_text_via_dotool(text: &str) -> Result<(), String> {
    use std::io::Write;
    use std::process::Stdio;

    let mut child = Command::new("dotool")
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Failed to spawn dotool: {}", e))?;

    if let Some(mut stdin) = child.stdin.take() {
        // dotool uses "type <text>" command
        writeln!(stdin, "type {}", text)
            .map_err(|e| format!("Failed to write to dotool stdin: {}", e))?;
    }

    let output = child
        .wait_with_output()
        .map_err(|e| format!("Failed to wait for dotool: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("dotool failed: {}", stderr));
    }

    Ok(())
}

/// Type text directly via ydotool (uinput-based, requires ydotoold daemon).
#[cfg(target_os = "linux")]
fn type_text_via_ydotool(text: &str) -> Result<(), String> {
    let output = Command::new("ydotool")
        .arg("type")
        .arg("--")
        .arg(text)
        .output()
        .map_err(|e| format!("Failed to execute ydotool: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("ydotool failed: {}", stderr));
    }

    Ok(())
}

/// Type text directly via kwtype (KDE Wayland virtual keyboard, uses KDE Fake Input protocol).
#[cfg(target_os = "linux")]
fn type_text_via_kwtype(text: &str) -> Result<(), String> {
    let output = Command::new("kwtype")
        .arg("--")
        .arg(text)
        .output()
        .map_err(|e| format!("Failed to execute kwtype: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("kwtype failed: {}", stderr));
    }

    Ok(())
}

/// Write text to clipboard via wl-copy (Wayland clipboard tool).
/// Uses Stdio::null() to avoid blocking on repeated calls — wl-copy forks a
/// daemon that inherits piped fds, causing read_to_end to hang indefinitely.
#[cfg(target_os = "linux")]
fn write_clipboard_via_wl_copy(text: &str) -> Result<(), String> {
    use std::process::Stdio;
    let status = Command::new("wl-copy")
        .arg("--")
        .arg(text)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| format!("Failed to execute wl-copy: {}", e))?;

    if !status.success() {
        return Err("wl-copy failed".into());
    }

    Ok(())
}

/// Send a key combination (e.g., Ctrl+V) via wtype on Wayland.
#[cfg(target_os = "linux")]
fn send_key_combo_via_wtype(paste_method: &PasteMethod) -> Result<(), String> {
    let args: Vec<&str> = match paste_method {
        PasteMethod::CtrlV => vec!["-M", "ctrl", "-k", "v", "-m", "ctrl"],
        PasteMethod::ShiftInsert => vec!["-M", "shift", "-k", "Insert", "-m", "shift"],
        PasteMethod::CtrlShiftV => vec![
            "-M", "ctrl", "-M", "shift", "-k", "v", "-m", "shift", "-m", "ctrl",
        ],
        _ => return Err("Unsupported paste method".into()),
    };

    let output = Command::new("wtype")
        .args(&args)
        .output()
        .map_err(|e| format!("Failed to execute wtype: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("wtype failed: {}", stderr));
    }

    Ok(())
}

/// Send a key combination (e.g., Ctrl+V) via dotool.
#[cfg(target_os = "linux")]
fn send_key_combo_via_dotool(paste_method: &PasteMethod) -> Result<(), String> {
    let command = match paste_method {
        PasteMethod::CtrlV => "echo key ctrl+v | dotool",
        PasteMethod::ShiftInsert => "echo key shift+insert | dotool",
        PasteMethod::CtrlShiftV => "echo key ctrl+shift+v | dotool",
        _ => return Err("Unsupported paste method".into()),
    };
    use std::process::Stdio;
    let status = Command::new("sh")
        .arg("-c")
        .arg(command)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| format!("Failed to execute dotool: {}", e))?;
    if !status.success() {
        return Err("dotool failed".into());
    }

    Ok(())
}

#[cfg(target_os = "linux")]
fn ydotool_key_args(
    paste_method: &PasteMethod,
    syntax: YdotoolKeySyntax,
) -> Result<&'static [&'static str], String> {
    let args = match (paste_method, syntax) {
        (PasteMethod::CtrlV, YdotoolKeySyntax::Symbolic) => &["key", "ctrl+v"][..],
        (PasteMethod::CtrlShiftV, YdotoolKeySyntax::Symbolic) => &["key", "ctrl+shift+v"][..],
        (PasteMethod::ShiftInsert, YdotoolKeySyntax::Symbolic) => &["key", "shift+insert"][..],
        (PasteMethod::CtrlV, YdotoolKeySyntax::RawKeycodes) => {
            &["key", "29:1", "47:1", "47:0", "29:0"][..]
        }
        (PasteMethod::CtrlShiftV, YdotoolKeySyntax::RawKeycodes) => {
            &["key", "29:1", "42:1", "47:1", "47:0", "42:0", "29:0"][..]
        }
        (PasteMethod::ShiftInsert, YdotoolKeySyntax::RawKeycodes) => {
            &["key", "42:1", "110:1", "110:0", "42:0"][..]
        }
        _ => return Err("Unsupported paste method".into()),
    };

    Ok(args)
}

/// Send a key combination (e.g., Ctrl+V) via ydotool (requires ydotoold daemon).
#[cfg(target_os = "linux")]
fn send_key_combo_via_ydotool(paste_method: &PasteMethod) -> Result<(), String> {
    let syntax = detect_ydotool_key_syntax();
    let args = ydotool_key_args(paste_method, syntax)?;

    let output = Command::new("ydotool")
        .args(args)
        .output()
        .map_err(|e| format!("Failed to execute ydotool: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("ydotool failed: {}", stderr));
    }

    Ok(())
}

/// Send a key combination (e.g., Ctrl+V) via xdotool on X11.
#[cfg(target_os = "linux")]
fn send_key_combo_via_xdotool(paste_method: &PasteMethod) -> Result<(), String> {
    let key_combo = match paste_method {
        PasteMethod::CtrlV => "ctrl+v",
        PasteMethod::CtrlShiftV => "ctrl+shift+v",
        PasteMethod::ShiftInsert => "shift+Insert",
        _ => return Err("Unsupported paste method".into()),
    };

    let output = Command::new("xdotool")
        .arg("key")
        .arg("--clearmodifiers")
        .arg(key_combo)
        .output()
        .map_err(|e| format!("Failed to execute xdotool: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("xdotool failed: {}", stderr));
    }

    Ok(())
}

/// Pastes text by invoking an external script.
/// The script receives the text to paste as a single argument.
fn paste_via_external_script(text: &str, script_path: &str) -> Result<(), String> {
    info!("Pasting via external script: {}", script_path);

    // Do not capture the script's stdio. Wayland clipboard helpers such as
    // wl-copy may fork a background selection daemon that inherits those file
    // descriptors; waiting for captured output would then block until the
    // clipboard selection is replaced instead of returning after the script
    // itself exits.
    use std::process::Stdio;
    let status = Command::new(script_path)
        .arg(text)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| format!("Failed to execute external script '{}': {}", script_path, e))?;

    if !status.success() {
        return Err(format!(
            "External script '{}' failed with exit code {:?}",
            script_path,
            status.code()
        ));
    }

    Ok(())
}

/// Types text directly by simulating key presses (FR-005-05).
/// `newline_mode` decides how `\n` is sent — Enter or Shift+Enter
/// (AC-005-07) — and `char_delay_ms` paces remote/legacy targets.
fn paste_direct(
    text: &str,
    app_handle: &AppHandle,
    newline_mode: NewlineMode,
    char_delay_ms: u64,
    #[cfg(target_os = "linux")] typing_tool: TypingTool,
) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        // The native tools type `\n` as Return (correct for raw mode) and
        // have no per-char pacing; custom modes fall through to enigo.
        if newline_mode == NewlineMode::Raw && char_delay_ms == 0 {
            if try_direct_typing_linux(text, typing_tool)? {
                return Ok(());
            }
            info!("Falling back to enigo for direct text input");
        }
    }

    with_enigo(app_handle, |enigo| {
        insertion::type_text_direct(enigo, text, newline_mode, char_delay_ms)
    })
}

#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn send_return_key(enigo: &mut Enigo, key_type: AutoSubmitKey) -> Result<(), String> {
    send_return_key_guarded(enigo, key_type, &|| Ok(()))
}

fn send_return_key_guarded(
    enigo: &mut Enigo,
    key_type: AutoSubmitKey,
    can_deliver: &dyn Fn() -> Result<(), String>,
) -> Result<(), String> {
    // FR-005-01: a modifier still held from the shortcut would turn the
    // injected Return into a chord (e.g. Ctrl held → Ctrl+Enter).
    crate::input::await_shortcut_modifier_release();
    can_deliver()?;
    let _guard = crate::input::InjectionGuard::begin();
    match key_type {
        AutoSubmitKey::Enter => {
            enigo
                .key(Key::Return, Direction::Press)
                .map_err(|e| format!("Failed to press Return key: {}", e))?;
            enigo
                .key(Key::Return, Direction::Release)
                .map_err(|e| format!("Failed to release Return key: {}", e))?;
        }
        AutoSubmitKey::CtrlEnter => {
            enigo
                .key(Key::Control, Direction::Press)
                .map_err(|e| format!("Failed to press Control key: {}", e))?;
            enigo
                .key(Key::Return, Direction::Press)
                .map_err(|e| format!("Failed to press Return key: {}", e))?;
            enigo
                .key(Key::Return, Direction::Release)
                .map_err(|e| format!("Failed to release Return key: {}", e))?;
            enigo
                .key(Key::Control, Direction::Release)
                .map_err(|e| format!("Failed to release Control key: {}", e))?;
        }
        AutoSubmitKey::CmdEnter => {
            enigo
                .key(Key::Meta, Direction::Press)
                .map_err(|e| format!("Failed to press Meta/Cmd key: {}", e))?;
            enigo
                .key(Key::Return, Direction::Press)
                .map_err(|e| format!("Failed to press Return key: {}", e))?;
            enigo
                .key(Key::Return, Direction::Release)
                .map_err(|e| format!("Failed to release Return key: {}", e))?;
            enigo
                .key(Key::Meta, Direction::Release)
                .map_err(|e| format!("Failed to release Meta/Cmd key: {}", e))?;
        }
    }

    Ok(())
}

/// Send the configured auto-submit key (Enter / Ctrl+Enter / Cmd+Enter) on
/// its own — no paste. Used by the spoken "enviar" command (FR-002-17,
/// AC-002-10), which submits after the dictation text is inserted.
pub fn send_auto_submit_key(app_handle: &AppHandle) -> Result<(), String> {
    send_auto_submit_key_guarded(app_handle, &|| Ok(()))
}

pub(crate) fn send_auto_submit_key_guarded(
    app_handle: &AppHandle,
    can_deliver: &dyn Fn() -> Result<(), String>,
) -> Result<(), String> {
    let settings = get_settings(app_handle);
    std::thread::sleep(Duration::from_millis(50));
    with_enigo(app_handle, |enigo| {
        send_return_key_guarded(enigo, settings.auto_submit_key, can_deliver)
    })?;
    insertion_spacing::forget_insertion();
    Ok(())
}

/// Paste text into the focused window using the configured `insertion_method`
/// (F005, ADR-0002). This is the main entry point for text insertion.
///
/// Resolution (see [`crate::insertion`]):
/// - `auto` (default): Ctrl+V for ordinary apps, direct typing for the known
///   remote/legacy targets (`mstsc.exe`, `wfica32.exe`, `vmconnect.exe`,
///   `CDViewer.exe`).
/// - Elevated/UIPI targets, missing focus and (optionally) focus changes
///   degrade to `clipboard_only`: copy + warn via
///   [`insertion::CLIPBOARD_ONLY_WARNING_EVENT`].
/// - Legacy reconciliation: `paste_method` still picks the chord under a
///   `paste` method (so stored `ctrl_shift_v` survives) and `external_script`
///   remains an unconditional escape hatch.
///
/// Delivery problems land in the returned [`InsertionReport`] (status
/// `failed` + `error`) so the pipeline can record them in history
/// (FR-005-11) — the function itself never fails.
pub fn paste(text: String, app_handle: AppHandle) -> InsertionReport {
    paste_dispatch(text, app_handle, None, None, InsertionKind::Reinsertion)
}

/// Session variant of [`paste`]: consumes the window token captured at
/// session stop so `clipboard_only_on_window_change` (FR-005-09) compares
/// "the window that was focused when the user stopped talking", not whatever
/// a background `paste_last` happens to see.
pub(crate) fn paste_for_session(text: String, app_handle: AppHandle) -> InsertionReport {
    paste_dispatch(
        text,
        app_handle,
        insertion::take_session_window(),
        None,
        InsertionKind::Dictation,
    )
}

fn check_delivery(guard: Option<&dyn Fn() -> Result<(), String>>) -> Result<(), String> {
    guard.map_or(Ok(()), |check| check())
}

/// Guarded translation delivery keeps cancellation and the activation target
/// live through clipboard delays, modifier waits and direct typing.
pub(crate) fn paste_for_translation(
    text: String,
    app_handle: AppHandle,
    can_deliver: &dyn Fn() -> Result<(), String>,
) -> InsertionReport {
    paste_dispatch(
        text,
        app_handle,
        insertion::take_session_window(),
        Some(can_deliver),
        InsertionKind::Dictation,
    )
}

/// Whether an insertion continues the user's dictation (F014) or re-inserts an
/// older text, which never gets a space of its own (FR-014-05).
#[derive(Clone, Copy, PartialEq, Eq)]
enum InsertionKind {
    Dictation,
    Reinsertion,
}

/// Shape the text for `insertion_spacing`. Only insertions that type or paste
/// into the target get the leading space: a copied text has no "before", and an
/// external script receives exactly what was dictated.
fn apply_insertion_spacing(
    text: &str,
    spacing: InsertionSpacing,
    kind: InsertionKind,
    plan: &InsertionPlan,
    window_id: Option<usize>,
) -> String {
    match spacing {
        InsertionSpacing::AlwaysTrailing => format!("{text} "),
        InsertionSpacing::Smart
            if kind == InsertionKind::Dictation
                && matches!(plan, InsertionPlan::Paste(_) | InsertionPlan::Type { .. }) =>
        {
            insertion_spacing::with_continuation_space(window_id, text)
        }
        InsertionSpacing::Smart | InsertionSpacing::None => text.to_string(),
    }
}

/// Remember where the text landed, for the space of the next dictation.
fn track_insertion(
    report: &InsertionReport,
    window_id: Option<usize>,
    text: &str,
    submitted: bool,
) {
    match report.status {
        InsertionStatus::Inserted => {
            insertion_spacing::record_insertion(window_id, text, submitted)
        }
        InsertionStatus::Failed => insertion_spacing::forget_insertion(),
        InsertionStatus::Copied => {}
    }
}

fn paste_dispatch(
    text: String,
    app_handle: AppHandle,
    session_window: Option<usize>,
    can_deliver: Option<&dyn Fn() -> Result<(), String>>,
    kind: InsertionKind,
) -> InsertionReport {
    let settings = get_settings(&app_handle);
    let requested = settings.insertion_method;

    let target = insertion::probe_foreground_target();
    let plan = insertion::resolve_plan(&InsertionContext {
        requested,
        paste_method: settings.paste_method,
        newline_mode: settings.newline_mode,
        type_char_delay_ms: settings.type_char_delay_ms,
        clipboard_only_on_window_change: settings.clipboard_only_on_window_change,
        text_len: text.chars().count(),
        session_window,
        target: target.clone(),
    });
    let spaced = apply_insertion_spacing(
        &text,
        settings.insertion_spacing,
        kind,
        &plan,
        target.window_id,
    );

    info!(
        "Insertion plan {plan:?} (requested {requested:?}, exe {:?}, delay before: {}ms, delay after: {}ms)",
        target.exe_name, settings.paste_delay_ms, settings.paste_delay_after_ms
    );

    let submitted = settings.auto_submit && plan.sends_auto_submit();
    // The space that continues the previous dictation belongs to that place,
    // not to wherever the user pastes the copy.
    let copied = match settings.insertion_spacing {
        InsertionSpacing::AlwaysTrailing => &spaced,
        InsertionSpacing::Smart | InsertionSpacing::None => &text,
    };
    let report = deliver(
        &spaced,
        copied,
        app_handle,
        &settings,
        plan,
        &target,
        can_deliver,
    );
    track_insertion(&report, target.window_id, &spaced, submitted);
    report
}

/// Carry out `plan` and report the outcome. `copied` is what
/// `ClipboardHandling::CopyToClipboard` leaves in the clipboard.
fn deliver(
    text: &str,
    copied: &str,
    app_handle: AppHandle,
    settings: &AppSettings,
    plan: InsertionPlan,
    target: &insertion::ForegroundTarget,
    can_deliver: Option<&dyn Fn() -> Result<(), String>>,
) -> InsertionReport {
    let clipboard_handling = settings.clipboard_handling;
    let paste_delay_ms = settings.paste_delay_ms;
    let paste_delay_after_ms = settings.paste_delay_after_ms;
    let requested = settings.insertion_method;

    let started = Instant::now();
    let result = if let Err(error) = check_delivery(can_deliver) {
        Err(error)
    } else {
        match plan {
            InsertionPlan::ClipboardOnly(reason) => {
                // FR-005-07/08/09: nothing is injected — copy, warn loudly, and
                // tell the frontend why (AC-005-05's "aviso").
                let write = write_text_to_clipboard(&app_handle, text);
                let warning = ClipboardOnlyWarning {
                    reason,
                    exe_name: target.exe_name.clone(),
                };
                if let Err(e) = app_handle.emit(insertion::CLIPBOARD_ONLY_WARNING_EVENT, &warning) {
                    log::warn!("Failed to emit clipboard-only warning: {e}");
                }
                match reason {
                    insertion::ClipboardOnlyReason::Requested => {
                        info!("insertion_method=clipboard_only: text copied, not inserted")
                    }
                    _ => log::warn!(
                        "Insertion degraded to clipboard_only ({reason:?}, exe {:?}): text copied",
                        target.exe_name
                    ),
                }
                write
            }

            InsertionPlan::Paste(chord) => {
                // Debug-gated receipt-sequenced paste (#502): restore the clipboard
                // after the target actually reads the transcript, not on a timer.
                // On success it fully handles the paste (including auto-submit and
                // clipboard handling) asynchronously; on failure fall through to
                // the legacy path untouched.
                #[cfg(any(target_os = "macos", target_os = "windows"))]
                if settings.reliable_paste && can_deliver.is_none() {
                    let reliable_result = with_enigo(&app_handle, |enigo| {
                        crate::paste_tx::try_reliable_paste(
                            text,
                            &app_handle,
                            &chord,
                            enigo,
                            settings.auto_submit,
                            settings.auto_submit_key,
                            settings.clipboard_handling,
                        )
                    });
                    match reliable_result {
                        Ok(()) => {
                            return InsertionReport {
                                status: InsertionStatus::Inserted,
                                plan,
                                requested,
                                clipboard_only_reason: None,
                                elapsed: started.elapsed(),
                                error: None,
                            };
                        }
                        Err(e) => {
                            log::warn!(
                                "Reliable paste unavailable ({e}); falling back to legacy paste"
                            )
                        }
                    }
                }
                paste_via_clipboard(
                    text,
                    &app_handle,
                    &chord,
                    paste_delay_ms,
                    paste_delay_after_ms,
                    can_deliver,
                )
            }

            InsertionPlan::Type {
                newline_mode,
                char_delay_ms,
            } => {
                if let Some(guard) = can_deliver {
                    with_enigo(&app_handle, |enigo| {
                        insertion::type_text_direct_guarded(
                            enigo,
                            text,
                            newline_mode,
                            char_delay_ms,
                            guard,
                            true,
                        )
                    })
                } else {
                    paste_direct(
                        text,
                        &app_handle,
                        newline_mode,
                        char_delay_ms,
                        #[cfg(target_os = "linux")]
                        settings.typing_tool,
                    )
                }
            }

            InsertionPlan::ExternalScript if can_deliver.is_some() => {
                Err("translation_insertion_unsupported".to_string())
            }
            InsertionPlan::ExternalScript => {
                match settings
                    .external_script_path
                    .as_ref()
                    .filter(|p| !p.is_empty())
                {
                    Some(script_path) => paste_via_external_script(text, script_path),
                    None => Err("External script path is not configured".to_string()),
                }
            }
        }
    };

    let succeeded = result.is_ok();
    let mut error = result.err();

    // Auto-submit: send Enter/Ctrl+Enter/Cmd+Enter after the text landed —
    // never for clipboard_only (nothing was injected to submit). The delay
    // gives the target app a beat to absorb the text before Return arrives.
    // A failed submit is logged but does not fail the insertion: the text
    // already reached the target (same policy as the legacy path).
    if succeeded && settings.auto_submit && plan.sends_auto_submit() {
        std::thread::sleep(Duration::from_millis(50));
        if let Err(submit_error) = with_enigo(&app_handle, |enigo| {
            send_return_key_guarded(enigo, settings.auto_submit_key, &|| {
                check_delivery(can_deliver)
            })
        }) {
            log::warn!("Insertion succeeded, but auto-submit failed: {submit_error}");
        }
    }

    // After inserting, optionally copy to clipboard based on settings
    if succeeded
        && clipboard_handling == ClipboardHandling::CopyToClipboard
        && check_delivery(can_deliver).is_ok()
    {
        if let Err(e) = write_text_to_clipboard(&app_handle, copied) {
            log::warn!("Insertion succeeded, but copy-to-clipboard failed: {e}");
            error.get_or_insert(e);
        }
    }

    let status = if succeeded {
        match plan {
            InsertionPlan::ClipboardOnly(_) => InsertionStatus::Copied,
            _ => InsertionStatus::Inserted,
        }
    } else {
        InsertionStatus::Failed
    };

    InsertionReport {
        status,
        plan,
        requested,
        clipboard_only_reason: match plan {
            InsertionPlan::ClipboardOnly(reason) => Some(reason),
            _ => None,
        },
        elapsed: started.elapsed(),
        error,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    /// FR-014-05 / AC-014-07: the leading space belongs to `smart` dictations
    /// that are typed or pasted; `always_trailing` keeps the old behavior.
    #[test]
    fn insertion_spacing_only_shapes_what_the_setting_asks_for() {
        let paste = InsertionPlan::Paste(PasteMethod::CtrlV);
        let copy = InsertionPlan::ClipboardOnly(insertion::ClipboardOnlyReason::Requested);
        let shape = |spacing, kind, plan: &InsertionPlan| {
            apply_insertion_spacing("Oi.", spacing, kind, plan, None)
        };
        for kind in [InsertionKind::Dictation, InsertionKind::Reinsertion] {
            for plan in [paste, copy, InsertionPlan::ExternalScript] {
                assert_eq!(shape(InsertionSpacing::AlwaysTrailing, kind, &plan), "Oi. ");
                assert_eq!(shape(InsertionSpacing::None, kind, &plan), "Oi.");
                // No previous insertion in this window: nothing to continue.
                assert_eq!(shape(InsertionSpacing::Smart, kind, &plan), "Oi.");
            }
        }
    }

    #[test]
    fn translation_guard_rechecks_cancel_and_restores_before_return() {
        let cancelled = Cell::new(false);
        let restored = Cell::new(false);
        let check = || {
            if cancelled.get() {
                Err("cancelled".to_string())
            } else {
                Ok(())
            }
        };
        assert_eq!(check_delivery(Some(&check)), Ok(()));
        // A cancellation arrives during the paste delay, after the initial check.
        cancelled.set(true);
        let result = finish_clipboard_paste(check_delivery(Some(&check)), 0, || restored.set(true));
        assert_eq!(result, Err("cancelled".to_string()));
        assert!(restored.get());
        assert_eq!(check_delivery(None), Ok(()));
    }

    #[cfg(target_os = "linux")]
    const YDOTOOL_0_1_8_HELP: &str = r#"
Usage: key [--delay <ms>] [--key-delay <ms>] [--repeat <times>] [--repeat-delay <ms>] <key sequence> ...
Each key sequence can be any number of modifiers and keys, separated by plus (+)
For example: alt+r Alt+F4 CTRL+alt+f3 aLT+1+2+3 ctrl+Backspace
"#;

    #[cfg(target_os = "linux")]
    const YDOTOOL_1_0_4_HELP: &str = r#"
Usage: key [OPTION]... [KEYCODES]...
Since there's no way to know how many keyboard layouts are there in the world,
we're using raw keycodes now.
Syntax: <keycode>:<pressed>
e.g. 28:1 28:0 means pressing on the Enter button on a standard US keyboard.
"#;

    #[cfg(target_os = "linux")]
    #[test]
    fn classifies_ydotool_0_1_8_symbolic_help() {
        assert_eq!(
            classify_ydotool_key_syntax(YDOTOOL_0_1_8_HELP),
            Some(YdotoolKeySyntax::Symbolic)
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn classifies_ydotool_1_0_4_raw_keycode_help() {
        assert_eq!(
            classify_ydotool_key_syntax(YDOTOOL_1_0_4_HELP),
            Some(YdotoolKeySyntax::RawKeycodes)
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn unknown_ydotool_help_falls_back_to_raw_keycodes() {
        let syntax = classify_ydotool_key_syntax("unrecognized help output")
            .unwrap_or(YDOTOOL_UNKNOWN_HELP_FALLBACK);

        assert_eq!(syntax, YdotoolKeySyntax::RawKeycodes);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn generates_symbolic_ydotool_arguments_for_all_paste_methods() {
        assert_eq!(
            ydotool_key_args(&PasteMethod::CtrlV, YdotoolKeySyntax::Symbolic).unwrap(),
            ["key", "ctrl+v"]
        );
        assert_eq!(
            ydotool_key_args(&PasteMethod::CtrlShiftV, YdotoolKeySyntax::Symbolic).unwrap(),
            ["key", "ctrl+shift+v"]
        );
        assert_eq!(
            ydotool_key_args(&PasteMethod::ShiftInsert, YdotoolKeySyntax::Symbolic).unwrap(),
            ["key", "shift+insert"]
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn generates_raw_ydotool_arguments_for_all_paste_methods() {
        assert_eq!(
            ydotool_key_args(&PasteMethod::CtrlV, YdotoolKeySyntax::RawKeycodes).unwrap(),
            ["key", "29:1", "47:1", "47:0", "29:0"]
        );
        assert_eq!(
            ydotool_key_args(&PasteMethod::CtrlShiftV, YdotoolKeySyntax::RawKeycodes).unwrap(),
            ["key", "29:1", "42:1", "47:1", "47:0", "42:0", "29:0"]
        );
        assert_eq!(
            ydotool_key_args(&PasteMethod::ShiftInsert, YdotoolKeySyntax::RawKeycodes).unwrap(),
            ["key", "42:1", "110:1", "110:0", "42:0"]
        );
    }

    /// Auto-submit gating moved to `InsertionPlan::sends_auto_submit` —
    /// clipboard_only never submits (nothing was injected); every plan that
    /// touches the target may.
    #[test]
    fn auto_submit_skips_clipboard_only_plans() {
        assert!(
            !InsertionPlan::ClipboardOnly(insertion::ClipboardOnlyReason::Requested)
                .sends_auto_submit()
        );
        assert!(InsertionPlan::Paste(PasteMethod::CtrlV).sends_auto_submit());
        assert!(InsertionPlan::Type {
            newline_mode: NewlineMode::Raw,
            char_delay_ms: 0,
        }
        .sends_auto_submit());
        assert!(InsertionPlan::ExternalScript.sends_auto_submit());
    }

    #[test]
    fn clipboard_is_restored_before_key_injection_error_is_returned() {
        let restored = Cell::new(false);
        let result = finish_clipboard_paste(Err("input failed".into()), 0, || {
            restored.set(true);
        });

        assert_eq!(result.unwrap_err(), "input failed");
        assert!(restored.get());
    }

    #[cfg(unix)]
    #[test]
    fn external_script_does_not_wait_for_inherited_stdio() {
        use std::fs;
        use std::os::unix::fs::PermissionsExt;
        use std::sync::mpsc;
        use std::thread;

        let script_path = std::env::temp_dir().join(format!(
            "transcreve-ai-external-script-{}-{}.sh",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("system clock should be after UNIX_EPOCH")
                .as_nanos()
        ));
        fs::write(&script_path, "#!/bin/sh\nsleep 3 &\nexit 0\n").expect("write external script");
        let mut permissions = fs::metadata(&script_path)
            .expect("read external script metadata")
            .permissions();
        permissions.set_mode(0o700);
        fs::set_permissions(&script_path, permissions).expect("make external script executable");

        let (sender, receiver) = mpsc::channel();
        let script_path_for_thread = script_path.clone();
        thread::spawn(move || {
            let result =
                paste_via_external_script("test", script_path_for_thread.to_str().unwrap());
            sender.send(result).expect("send script result");
        });

        let result = receiver
            .recv_timeout(Duration::from_secs(1))
            .expect("external script should return without waiting for its child");
        fs::remove_file(script_path).expect("remove external script");
        assert!(result.is_ok());
    }
}
