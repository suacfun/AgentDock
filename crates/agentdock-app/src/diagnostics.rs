use agentdock_adapters::AdapterEnvironment;
use agentdock_adapters::cli::{probe_version, resolve_executable};
use agentdock_core::models::ToolDiagnostic;
use std::path::PathBuf;

struct ToolSpec {
    id: &'static str,
    display_name: &'static str,
    commands: &'static [&'static str],
    version_args: &'static [&'static str],
    install_url: &'static str,
    install_hint: &'static str,
}

const TOOLS: &[ToolSpec] = &[
    ToolSpec {
        id: "git",
        display_name: "Git",
        commands: &["git"],
        version_args: &["--version"],
        install_url: "https://git-scm.com/downloads",
        install_hint: "Install Git for your OS and reopen the terminal.",
    },
    ToolSpec {
        id: "node",
        display_name: "Node.js",
        commands: &["node"],
        version_args: &["--version"],
        install_url: "https://nodejs.org/en/download",
        install_hint: "Install a supported Node.js LTS release.",
    },
    ToolSpec {
        id: "npm",
        display_name: "npm",
        commands: &["npm"],
        version_args: &["--version"],
        install_url: "https://docs.npmjs.com/downloading-and-installing-node-js-and-npm",
        install_hint: "npm ships with Node.js; install Node.js and reopen AgentDock.",
    },
    ToolSpec {
        id: "npx",
        display_name: "npx",
        commands: &["npx"],
        version_args: &["--version"],
        install_url: "https://docs.npmjs.com/cli/v11/commands/npx",
        install_hint: "npx ships with npm; install Node.js/npm and reopen AgentDock.",
    },
    ToolSpec {
        id: "pnpm",
        display_name: "pnpm",
        commands: &["pnpm"],
        version_args: &["--version"],
        install_url: "https://pnpm.io/installation",
        install_hint: "Install pnpm with Corepack or the official standalone installer.",
    },
    ToolSpec {
        id: "python",
        display_name: "Python",
        commands: &["python", "python3", "py"],
        version_args: &["--version"],
        install_url: "https://www.python.org/downloads/",
        install_hint: "Install Python 3 from python.org or your OS package manager.",
    },
    ToolSpec {
        id: "pip",
        display_name: "pip",
        commands: &["pip", "pip3"],
        version_args: &["--version"],
        install_url: "https://pip.pypa.io/en/stable/installation/",
        install_hint: "Install pip using the official instructions for your Python environment.",
    },
    ToolSpec {
        id: "uv",
        display_name: "uv",
        commands: &["uv"],
        version_args: &["--version"],
        install_url: "https://docs.astral.sh/uv/getting-started/installation/",
        install_hint: "Install uv from Astral's official instructions.",
    },
    ToolSpec {
        id: "uvx",
        display_name: "uvx",
        commands: &["uvx"],
        version_args: &["--version"],
        install_url: "https://docs.astral.sh/uv/guides/tools/",
        install_hint: "uvx ships with uv; install uv and reopen AgentDock.",
    },
    ToolSpec {
        id: "docker",
        display_name: "Docker",
        commands: &["docker"],
        version_args: &["--version"],
        install_url: "https://docs.docker.com/get-docker/",
        install_hint: "Install Docker Desktop or Docker Engine from the official guide.",
    },
    ToolSpec {
        id: "bun",
        display_name: "Bun",
        commands: &["bun"],
        version_args: &["--version"],
        install_url: "https://bun.sh/docs/installation",
        install_hint: "Install Bun from the official installation page.",
    },
    ToolSpec {
        id: "powershell",
        display_name: "PowerShell",
        commands: &["pwsh", "powershell"],
        version_args: &["--version"],
        install_url: "https://learn.microsoft.com/powershell/scripting/install/installing-powershell",
        install_hint: "Install PowerShell 7 from Microsoft's official instructions.",
    },
];

/// Detect tools and versions. This function never installs anything and never
/// modifies PATH or user configuration.
pub fn run_diagnostics(env: &AdapterEnvironment) -> Vec<ToolDiagnostic> {
    TOOLS
        .iter()
        .map(|spec| {
            let mut found: Option<(PathBuf, Option<String>)> = None;
            for command in spec.commands {
                if let Some(path) = resolve_executable(command, env, None) {
                    let mut version = probe_version(&path, spec.version_args, env, 3);
                    if version.is_none() && spec.id == "powershell" {
                        version = probe_version(
                            &path,
                            &["-NoProfile", "-Command", "$PSVersionTable.PSVersion.ToString()"],
                            env,
                            3,
                        );
                    }
                    found = Some((path, version));
                    break;
                }
            }
            match found {
                Some((path, version)) => ToolDiagnostic {
                    id: spec.id.to_string(),
                    display_name: spec.display_name.to_string(),
                    executable: spec.commands.first().copied().unwrap_or(spec.id).to_string(),
                    installed: true,
                    version: version.clone(),
                    path: Some(path),
                    executable_ok: true,
                    message: if version.is_none() {
                        Some(
                            "Executable exists, but the version probe timed out or returned no output".into(),
                        )
                    } else {
                        None
                    },
                    install_url: spec.install_url.to_string(),
                    install_hint: spec.install_hint.to_string(),
                },
                None => ToolDiagnostic {
                    id: spec.id.to_string(),
                    display_name: spec.display_name.to_string(),
                    executable: spec.commands.first().copied().unwrap_or(spec.id).to_string(),
                    installed: false,
                    version: None,
                    path: None,
                    executable_ok: false,
                    message: Some("Not found on PATH".into()),
                    install_url: spec.install_url.to_string(),
                    install_hint: spec.install_hint.to_string(),
                },
            }
        })
        .collect()
}
