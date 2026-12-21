//! The agent CLIs accenv knows how to isolate. Adding one means adding a row here.

pub struct Agent {
    pub name: &'static str,
    /// How to tell the official CLI which directory holds the account.
    pub select: Select,
    /// Directory the CLI uses when not told otherwise, relative to $HOME.
    pub default_dir: &'static str,
    /// Variables that would override the account's own login.
    pub conflicting: &'static [&'static str],
}

pub enum Select {
    /// An environment variable. Reaches the CLI however it is started.
    Var(&'static str),
    /// A command-line option. Only reaches the CLI when accenv starts it.
    Flag {
        flag: &'static str,
        /// Options always added with it.
        with: &'static [&'static str],
        /// Variable that keeps the login in the account's directory instead of a system
        /// keyring entry shared by every account.
        file_login_var: &'static str,
        /// Options the user cannot pass, because they would move to another directory.
        /// Written with '_'; the '-' spelling is refused too.
        reserved: &'static [&'static str],
    },
}

pub const AGENTS: &[Agent] = &[
    Agent {
        name: "claude",
        select: Select::Var("CLAUDE_CONFIG_DIR"),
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
        select: Select::Var("CODEX_HOME"),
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
    // Antigravity. Google does not document --gemini_dir or the file login variable, so
    // this was checked by hand with agy 1.6.1 on Linux (2026-12-21): each directory only
    // reads its own login, and an unknown option makes agy fail instead of ignoring it.
    Agent {
        name: "agy",
        select: Select::Flag {
            flag: "--gemini_dir",
            // Don't attach to a shared agy server started earlier (needs agy 1.6).
            with: &["--no-server"],
            file_login_var: "AGY_CLI_FORCE_FILE_TOKEN_STORAGE",
            reserved: &["gemini_dir", "app_data_dir"],
        },
        default_dir: ".gemini",
        // From https://antigravity.google/docs/install, checked 2026-12-21, except the
        // base URL, which agy reads but that page does not list.
        conflicting: &["AGY_ADC_AUTH", "GEMINI_API_KEY", "GOOGLE_GEMINI_BASE_URL"],
    },
];

pub fn find(name: &str) -> Result<&'static Agent, String> {
    AGENTS.iter().find(|a| a.name == name).ok_or_else(|| {
        let known: Vec<_> = AGENTS.iter().map(|a| a.name).collect();
        format!("unknown agent '{name}' (supported: {})", known.join(", "))
    })
}
