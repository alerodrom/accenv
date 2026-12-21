//! The agent CLIs accenv knows how to isolate. Adding one means adding a row here.

pub struct Agent {
    pub name: &'static str,
    /// Variable the official CLI reads to find its state directory.
    pub dir_var: &'static str,
    /// Directory the CLI uses when `dir_var` is unset, relative to $HOME.
    pub default_dir: &'static str,
    /// Variables that would override the account's own login.
    pub conflicting: &'static [&'static str],
}

pub const AGENTS: &[Agent] = &[
    Agent {
        name: "claude",
        dir_var: "CLAUDE_CONFIG_DIR",
        default_dir: ".claude",
        // From https://code.claude.com/docs/en/authentication (precedence list) and
        // https://code.claude.com/docs/en/env-vars, checked 2026-12-21. Every one of
        // these ranks above the /login stored in CLAUDE_CONFIG_DIR, or replaces it.
        conflicting: &[
            // Keys and tokens.
            "ANTHROPIC_API_KEY",
            "ANTHROPIC_AUTH_TOKEN",
            "ANTHROPIC_AWS_API_KEY",
            "CLAUDE_CODE_OAUTH_TOKEN",
            "CLAUDE_CODE_OAUTH_REFRESH_TOKEN",
            // Endpoint, and headers that can carry an Authorization value.
            "ANTHROPIC_BASE_URL",
            "ANTHROPIC_CUSTOM_HEADERS",
            // Anthropic profiles and workload identity federation.
            "ANTHROPIC_PROFILE",
            "ANTHROPIC_CONFIG_DIR",
            "ANTHROPIC_FEDERATION_RULE_ID",
            "ANTHROPIC_ORGANIZATION_ID",
            // Cloud providers: rank first of all.
            "CLAUDE_CODE_USE_BEDROCK",
            "CLAUDE_CODE_USE_VERTEX",
            "CLAUDE_CODE_USE_FOUNDRY",
            "CLAUDE_CODE_USE_MANTLE",
            "CLAUDE_CODE_USE_ANTHROPIC_AWS",
            "CLAUDE_CODE_USE_ANTHROPIC_GOOGLE_CLOUD",
        ],
    },
    Agent {
        name: "codex",
        dir_var: "CODEX_HOME",
        default_dir: ".codex",
        // From https://learn.chatgpt.com/docs/auth and
        // https://learn.chatgpt.com/docs/config-file/environment-variables, checked
        // 2026-12-16. OPENAI_API_KEY and OPENAI_BASE_URL are no longer documented as
        // read by Codex, but older versions did, so they stay.
        conflicting: &[
            "OPENAI_API_KEY",
            "OPENAI_BASE_URL",
            "CODEX_API_KEY",
            "CODEX_ACCESS_TOKEN",
            "OPENAI_FEDERATION_RULE_ID",
            "OPENAI_IDENTITY_TOKEN_FILE",
        ],
    },
];

pub fn find(name: &str) -> Result<&'static Agent, String> {
    AGENTS.iter().find(|a| a.name == name).ok_or_else(|| {
        let known: Vec<_> = AGENTS.iter().map(|a| a.name).collect();
        format!("unknown agent '{name}' (supported: {})", known.join(", "))
    })
}
