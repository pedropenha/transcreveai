use super::*;

// -- prompt flattening ---------------------------------------------------

#[test]
fn flatten_prompt_wraps_roles_in_tags() {
    let mut r = req("Be terse.", "Summarize this.");
    r.messages.push(LlmMessage {
        role: LlmRole::Assistant,
        content: "Sure.".to_string(),
    });
    r.messages.push(LlmMessage::user("And the title?"));

    let flat = flatten_prompt(&r);
    assert!(flat.starts_with("<system>\nBe terse.\n</system>"));
    assert!(flat.contains("<user>\nSummarize this.\n</user>"));
    assert!(flat.contains("<assistant>\nSure.\n</assistant>"));
    assert!(flat.ends_with("<user>\nAnd the title?\n</user>"));
}

#[test]
fn flatten_prompt_omits_empty_system() {
    let flat = flatten_prompt(&req("   ", "hi"));
    assert!(!flat.contains("<system>"));
    assert_eq!(flat, "<user>\nhi\n</user>");
}

// -- output parsing ------------------------------------------------------

#[test]
fn codex_jsonl_extracts_agent_messages_and_usage() {
    let stdout = concat!(
        r#"{"type":"thread.started","thread_id":"t1"}"#,
        "\n",
        r#"{"type":"item.completed","item":{"type":"reasoning","text":"thinking"}}"#,
        "\n",
        r#"{"type":"item.completed","item":{"type":"agent_message","text":"The answer."}}"#,
        "\n",
        r#"{"type":"turn.completed","usage":{"input_tokens":10,"output_tokens":4}}"#,
    );
    let (text, usage) = parse_codex_jsonl(stdout.as_bytes(), false).unwrap();
    assert_eq!(text, "The answer.");
    assert_eq!(usage.input_tokens, Some(10));
    assert_eq!(usage.output_tokens, Some(4));
}

#[test]
fn codex_jsonl_turn_failed_becomes_provider_error() {
    let stdout = r#"{"type":"turn.failed","error":{"message":"model exploded"}}"#;
    match parse_codex_jsonl(stdout.as_bytes(), false) {
        Err(LlmError::Provider(msg)) => assert!(msg.contains("model exploded")),
        other => panic!("expected Provider error, got {other:?}"),
    }
}

#[test]
fn codex_jsonl_falls_back_to_plain_text() {
    let (text, _) = parse_codex_jsonl(b"  plain answer  ", false).unwrap();
    assert_eq!(text, "plain answer");
}

#[test]
fn claude_json_reads_result_and_usage() {
    let stdout = r#"{"type":"result","is_error":false,"result":"hi there","usage":{"input_tokens":3,"output_tokens":2}}"#;
    let (text, usage) = parse_claude_json(stdout.as_bytes(), false).unwrap();
    assert_eq!(text, "hi there");
    assert_eq!(usage.input_tokens, Some(3));
}

#[test]
fn claude_json_is_error_maps_to_provider_error() {
    let stdout = r#"{"type":"result","is_error":true,"result":"hit a limit"}"#;
    match parse_claude_json(stdout.as_bytes(), false) {
        Err(LlmError::Provider(msg)) => assert!(msg.contains("hit a limit")),
        other => panic!("expected Provider error, got {other:?}"),
    }
}

#[test]
fn plain_text_rejects_empty_output() {
    assert!(matches!(
        parse_plain_text(b"   \n ", false),
        Err(LlmError::Provider(_))
    ));
}

#[test]
fn truncated_json_never_returns_partially_parsed_text() {
    // A claude JSON result cut by the byte cap mid-string must error —
    // the fallback to "plain text" would otherwise surface half-parsed
    // JSON as the completion.
    let cut = br#"{"type":"result","is_error":false,"result":"hi th"#;
    assert!(matches!(
        parse_claude_json(cut, true),
        Err(LlmError::Provider(_))
    ));
    // Same for codex JSONL with zero parseable events.
    assert!(matches!(
        parse_codex_jsonl(cut, true),
        Err(LlmError::Provider(_))
    ));
    // Untruncated: the same bytes take the plain-text fallback.
    assert!(parse_claude_json(cut, false).is_ok());
    // Truncated JSONL with a complete agent message keeps the parsed
    // part and marks the cut.
    let stdout = concat!(
        r#"{"type":"item.completed","item":{"type":"agent_message","text":"The answer."}}"#,
        "\n",
        r#"{"type":"item.completed","item":{"type":"agent_mes"#,
    );
    let (text, _) = parse_codex_jsonl(stdout.as_bytes(), true).unwrap();
    assert_eq!(text, "The answer.\n\n[response truncated]");
    // Truncated plain text is still returned, marked.
    let (text, _) = parse_plain_text(b"a plain answer", true).unwrap();
    assert_eq!(text, "a plain answer\n\n[response truncated]");
}

#[test]
fn cap_text_truncates_with_marker() {
    let long = "x".repeat(MAX_STDOUT_CHARS + 100);
    let capped = cap_text(long);
    assert!(capped.ends_with("[response truncated]"));
    assert!(capped.chars().count() <= MAX_STDOUT_CHARS + 30);
}

// ---------------------------------------------------------------------------
// Failure classification (the app reconnects the login itself — the UI never
// sees the CLI's text, only the typed kind)
// ---------------------------------------------------------------------------

fn claude_error(result: &str) -> Vec<u8> {
    serde_json::json!({"type": "result", "is_error": true, "result": result})
        .to_string()
        .into_bytes()
}

#[test]
fn classifies_an_expired_claude_login() {
    let stdout = claude_error(
        "Failed to authenticate: this login reached its time limit. Run /login to sign in again.",
    );
    assert_eq!(classify_claude_failure(&stdout), CliFailure::LoginRequired);
}

#[test]
fn classifies_a_missing_claude_login() {
    for text in [
        "Not logged in · Please run /login",
        "Invalid API key · Please run /login",
        "OAuth token has expired. Please obtain a new token or refresh your existing token.",
    ] {
        assert_eq!(
            classify_claude_failure(&claude_error(text)),
            CliFailure::LoginRequired,
            "{text}"
        );
    }
}

#[test]
fn classifies_a_claude_usage_limit() {
    for text in [
        "Claude AI usage limit reached|1767225600",
        "You've hit your session limit · resets 5pm",
        "API Error: 429 rate_limit_error",
    ] {
        assert_eq!(
            classify_claude_failure(&claude_error(text)),
            CliFailure::UsageLimit,
            "{text}"
        );
    }
}

#[test]
fn classifies_a_claude_network_failure() {
    for text in [
        "API Error: Connection error.",
        "getaddrinfo ENOTFOUND api.anthropic.com",
        "fetch failed",
    ] {
        assert_eq!(
            classify_claude_failure(&claude_error(text)),
            CliFailure::Network,
            "{text}"
        );
    }
}

#[test]
fn unknown_or_unparseable_claude_failures_are_other() {
    assert_eq!(
        classify_claude_failure(&claude_error("hit a limit")),
        CliFailure::Other
    );
    // Bare numbers or the word "network" in a model answer are not causes.
    assert_eq!(
        classify_claude_failure(&claude_error("Invoice 4290 for the network team")),
        CliFailure::Other
    );
    assert_eq!(classify_claude_failure(b"not json"), CliFailure::Other);
    assert_eq!(classify_claude_failure(b""), CliFailure::Other);
    // A successful result is not a failure kind either.
    let ok = br#"{"type":"result","is_error":false,"result":"Failed to authenticate"}"#;
    assert_eq!(classify_claude_failure(ok), CliFailure::Other);
}

#[test]
fn claude_json_is_error_with_expired_login_is_typed() {
    let stdout = claude_error("Failed to authenticate: this login reached its time limit");
    assert!(matches!(
        parse_claude_json(&stdout, false),
        Err(LlmError::Cli(CliFailure::LoginRequired))
    ));
}

#[test]
fn nonzero_exit_with_expired_login_is_typed() {
    let out = HeadlessOutput {
        stdout: claude_error("Failed to authenticate: this login reached its time limit"),
        stdout_truncated: false,
        stderr: Vec::new(),
        exit_code: Some(1),
        latency_ms: 10,
    };
    assert!(matches!(
        failure_from_exit(adapter_for("cli_agent/claude").unwrap(), &out),
        LlmError::Cli(CliFailure::LoginRequired)
    ));
}

#[test]
fn nonzero_exit_without_a_known_cause_keeps_the_generic_error() {
    let out = HeadlessOutput {
        stdout: Vec::new(),
        stdout_truncated: false,
        stderr: b"boom".to_vec(),
        exit_code: Some(1),
        latency_ms: 10,
    };
    match failure_from_exit(adapter_for("cli_agent/claude").unwrap(), &out) {
        LlmError::Provider(msg) => assert!(msg.contains("exited with code")),
        other => panic!("expected Provider, got {other:?}"),
    }
    // Adapters without a classifier (codex) never guess.
    let codex = adapter_for("cli_agent/codex").unwrap();
    let out = HeadlessOutput {
        stdout: claude_error("Failed to authenticate"),
        ..out
    };
    assert!(matches!(
        failure_from_exit(codex, &out),
        LlmError::Provider(_)
    ));
}

#[test]
fn cli_network_failures_are_transient_but_login_is_not() {
    assert!(LlmError::Cli(CliFailure::Network).is_transient());
    assert!(!LlmError::Cli(CliFailure::LoginRequired).is_transient());
    assert!(!LlmError::Cli(CliFailure::UsageLimit).is_transient());
    assert!(!LlmError::Cli(CliFailure::Other).is_transient());
}

#[test]
fn parses_claude_auth_status() {
    let logged_in =
        br#"{"loggedIn":true,"authMethod":"claude.ai","loginExpiresAt":"2026-12-31T00:00:00Z"}"#;
    let logged_out = br#"{"loggedIn":false,"authMethod":"none","loginExpiresAt":null}"#;
    assert_eq!(
        parse_claude_auth_status(logged_in),
        ClaudeAuthState::LoggedIn
    );
    assert_eq!(
        parse_claude_auth_status(logged_out),
        ClaudeAuthState::LoggedOut
    );
    assert_eq!(
        parse_claude_auth_status(b"garbage"),
        ClaudeAuthState::Unknown
    );
    assert_eq!(parse_claude_auth_status(b"{}"), ClaudeAuthState::Unknown);
}
