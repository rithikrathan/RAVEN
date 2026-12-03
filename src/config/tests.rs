use std::fs;

use tempfile::tempdir;

use super::*;

fn default_config() -> RavenConfig {
    RavenConfig::default()
}

fn assert_toml_has_all_defaults(toml_text: &str) {
    let value: toml::Value = toml::from_str(toml_text).expect("defaults must serialize to TOML");
    let root = value.as_table().expect("config root must be a table");

    let expected: &[(&str, &[&str])] = &[
        ("project", &["name"]),
        ("server", &["http_host", "http_port", "serve_static_dir"]),
        (
            "daemon",
            &[
                "pane_poll_interval_ms",
                "terminal_stream_interval_ms",
                "dispatcher_poll_interval_ms",
                "wake_retry_max_attempts",
                "wake_coalesce_window_ms",
                "wake_message",
            ],
        ),
        (
            "tmux",
            &[
                "shell_commands",
                "prompt_patterns",
                "capture_scrollback_lines",
            ],
        ),
        ("media", &["max_file_bytes", "allowed_extensions"]),
        ("security", &["redact_keys", "heavy_roles_require_approval"]),
    ];

    for (section, keys) in expected {
        let table = root
            .get(*section)
            .and_then(toml::Value::as_table)
            .unwrap_or_else(|| panic!("missing section [{section}]"));
        for key in *keys {
            assert!(table.contains_key(*key), "missing key {section}.{key}");
        }
    }

    assert_eq!(
        root["project"]["name"].as_str(),
        Some("raven"),
        "project.name default"
    );
    assert_eq!(
        root["server"]["http_port"].as_integer(),
        Some(7337),
        "server.http_port default"
    );
    assert_eq!(
        root["daemon"]["pane_poll_interval_ms"].as_integer(),
        Some(1000),
        "daemon.pane_poll_interval_ms default"
    );
    assert_eq!(
        root["tmux"]["capture_scrollback_lines"].as_integer(),
        Some(500),
        "tmux.capture_scrollback_lines default"
    );
    assert_eq!(
        root["media"]["max_file_bytes"].as_integer(),
        Some(20 * 1024 * 1024),
        "media.max_file_bytes default"
    );
    assert_eq!(
        root["security"]["heavy_roles_require_approval"].as_bool(),
        Some(true),
        "security.heavy_roles_require_approval default"
    );
}

#[test]
fn default_config_serializes_with_every_section_and_key() {
    let toml_text = toml::to_string_pretty(&default_config()).expect("serialize defaults");
    assert_toml_has_all_defaults(&toml_text);
}

#[test]
fn save_then_load_round_trips_default() {
    let dir = tempdir().expect("tempdir");
    let path = dir.path().join("config.toml");
    let config = default_config();

    config.save(&path).expect("save config");
    let loaded = RavenConfig::load(&path).expect("load config");

    assert_eq!(loaded, config);
}

#[test]
fn missing_file_returns_missing_config_error() {
    let dir = tempdir().expect("tempdir");
    let path = dir.path().join("does-not-exist.toml");

    let error = RavenConfig::load(&path).expect_err("missing file must fail");
    match error {
        ConfigError::MissingConfig { path: missing } => assert_eq!(missing, path),
        other => panic!("expected MissingConfig, got {other:?}"),
    }
}

#[test]
fn empty_project_name_fails_validation() {
    let mut config = default_config();
    config.project.name = "   ".to_string();

    assert!(matches!(
        config.validate(),
        Err(ConfigError::Validation { .. })
    ));
}

#[test]
fn zero_port_fails_validation() {
    let mut config = default_config();
    config.server.http_port = 0;

    assert!(matches!(
        config.validate(),
        Err(ConfigError::Validation { .. })
    ));
}

#[test]
fn empty_wake_message_fails_validation() {
    let mut config = default_config();
    config.daemon.wake_message.clear();

    assert!(matches!(
        config.validate(),
        Err(ConfigError::Validation { .. })
    ));
}

#[test]
fn invalid_prompt_regex_fails_validation() {
    let mut config = default_config();
    config.tmux.prompt_patterns[0].regex = "(".to_string();

    assert!(matches!(
        config.validate(),
        Err(ConfigError::Validation { .. })
    ));
}

#[test]
fn empty_shell_commands_fail_validation() {
    let mut config = default_config();
    config.tmux.shell_commands.clear();

    assert!(matches!(
        config.validate(),
        Err(ConfigError::Validation { .. })
    ));
}

#[test]
fn empty_allowed_extensions_fail_validation() {
    let mut config = default_config();
    config.media.allowed_extensions.clear();

    assert!(matches!(
        config.validate(),
        Err(ConfigError::Validation { .. })
    ));
}

#[test]
fn zero_interval_fails_validation() {
    let mut config = default_config();
    config.daemon.pane_poll_interval_ms = 0;

    assert!(matches!(
        config.validate(),
        Err(ConfigError::Validation { .. })
    ));
}

#[test]
fn for_root_derives_directory_name() {
    let dir = tempdir().expect("tempdir");
    let root = dir.path().join("my-raven-project");
    fs::create_dir(&root).expect("create root");

    let config = RavenConfig::for_root(&root);

    assert_eq!(config.project.name, "my-raven-project");
    assert_eq!(config.server, ServerConfig::default());
}

#[test]
fn load_from_root_reads_dot_raven_config() {
    let dir = tempdir().expect("tempdir");
    let config = RavenConfig::for_root(dir.path());

    let raven_dir = dir.path().join(RAVEN_DIR);
    fs::create_dir(&raven_dir).expect("create .raven");
    config
        .save(raven_dir.join(CONFIG_FILE))
        .expect("save config");

    let loaded = RavenConfig::load_from_root(dir.path()).expect("load config");
    assert_eq!(loaded, config);
}
