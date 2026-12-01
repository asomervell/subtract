use std::{
    collections::BTreeMap,
    env,
    path::{Path, PathBuf},
    process::{Child, Command},
};

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum RemoteApp {
    Editor,
    Files,
    Terminal,
    GrokBot,
    OhMyPi,
    Firefox,
}

impl RemoteApp {
    pub(crate) fn matches(self, app_id: &str) -> bool {
        let ids: &[&str] = match self {
            Self::Editor => &["com.system76.CosmicEdit"],
            Self::Files => &["com.system76.CosmicFiles"],
            Self::Terminal => &["com.system76.CosmicTerm"],
            Self::GrokBot => &["grok-bot", "grokbot"],
            Self::OhMyPi => &["com.subtractos.OhMyPi"],
            Self::Firefox => &["firefox", "firefox-esr", "org.mozilla.firefox"],
        };
        ids.iter().any(|id| app_id.eq_ignore_ascii_case(id))
    }

    fn command(self) -> (&'static str, &'static str, &'static [&'static str]) {
        match self {
            Self::Editor => (
                "COSMIC Text Editor",
                "/usr/bin/cosmic-edit",
                &["/workspace/notes.md"],
            ),
            Self::Files => ("COSMIC Files", "/usr/bin/cosmic-files", &["/workspace"]),
            Self::Terminal => (
                "COSMIC Terminal",
                "/usr/bin/cosmic-term",
                &["--working-directory=/workspace"],
            ),
            Self::GrokBot => ("Grok Bot", "/usr/local/bin/subtract-grok-bot", &[]),
            Self::OhMyPi => ("Oh My Pi", "/usr/local/bin/subtract-oh-my-pi", &[]),
            Self::Firefox => ("Firefox", "/usr/local/bin/subtract-firefox", &[]),
        }
    }
}

pub(crate) fn launchable_apps() -> &'static [RemoteApp] {
    use RemoteApp::{Editor, Files, Firefox, GrokBot, OhMyPi, Terminal};

    const APPS: &[RemoteApp] = &[Editor, Files, Terminal, GrokBot, OhMyPi, Firefox];
    if env::var_os("SUBTRACT_COSMIC_MODE").is_none_or(|value| value != "native") {
        &[]
    } else if env::var_os("SUBTRACT_LINUX_BROWSER").is_some_and(|value| value == "1") {
        APPS
    } else {
        &APPS[..5]
    }
}

pub(crate) struct AppLauncher {
    runtime: PathBuf,
    socket: PathBuf,
    apps: BTreeMap<RemoteApp, AppLaunch>,
}

struct AppLaunch {
    process: AppProcess,
    state: LaunchState,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LaunchState {
    Opening,
    Mapped,
    ReopenRequested,
}

impl AppLauncher {
    pub(crate) fn new(runtime: &Path, socket: &Path) -> Option<Self> {
        (!launchable_apps().is_empty()).then(|| Self {
            runtime: env::var_os("SUBTRACT_SESSION_RUNTIME_DIR")
                .map_or_else(|| runtime.to_owned(), PathBuf::from),
            socket: socket.to_owned(),
            apps: BTreeMap::new(),
        })
    }

    pub(crate) fn launch(&mut self, app: RemoteApp) -> Result<()> {
        self.poll();
        if !launchable_apps().contains(&app) {
            return Ok(());
        }
        if let Some(launch) = self.apps.get_mut(&app) {
            // The window can disappear before the application finishes shutting down.
            if launch.state == LaunchState::Mapped {
                launch.state = LaunchState::ReopenRequested;
            }
            return Ok(());
        }
        self.start(app)
    }

    pub(crate) fn mapped(&mut self, app_id: &str) {
        if let Some((_, launch)) = self.apps.iter_mut().find(|(app, _)| app.matches(app_id)) {
            launch.state = LaunchState::Mapped;
        }
    }

    fn start(&mut self, app: RemoteApp) -> Result<()> {
        let (name, program, arguments) = app.command();
        let mut command = Command::new(program);
        command.args(arguments).current_dir("/workspace");
        let process = spawn(command, name, &self.runtime, &self.socket, false)?;
        self.apps.insert(
            app,
            AppLaunch {
                process,
                state: LaunchState::Opening,
            },
        );
        Ok(())
    }

    pub(crate) fn poll(&mut self) {
        let mut reopen = Vec::new();
        self.apps.retain(|&app, launch| {
            if let Err(error) = launch.process.poll() {
                eprintln!("Check launched app {app:?}: {error:#}");
            }
            if launch.process.exited && launch.state == LaunchState::ReopenRequested {
                reopen.push(app);
            }
            !launch.process.exited
        });
        for app in reopen {
            if let Err(error) = self.start(app) {
                eprintln!("Reopen remote app {app:?}: {error:#}");
            }
        }
    }
}

pub(crate) struct AppProcess {
    name: &'static str,
    child: Child,
    essential: bool,
    exited: bool,
}

impl AppProcess {
    pub(crate) fn poll(&mut self) -> Result<()> {
        if self.exited {
            return Ok(());
        }
        let Some(status) = self.child.try_wait().context("poll Wayland process")? else {
            return Ok(());
        };
        self.exited = true;
        if !status.success() {
            if self.essential {
                bail!("Wayland {} exited with {status}", self.name);
            }
            eprintln!("Wayland {} exited with {status}", self.name);
        }
        Ok(())
    }
}

impl Drop for AppProcess {
    fn drop(&mut self) {
        if !self.exited {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

pub(crate) fn launch(runtime: &Path, socket: &Path, editor: bool) -> Result<Vec<AppProcess>> {
    let program = env::var_os("WAYLAND_BROWSER_DEMO").unwrap_or_else(|| "wayland-demo".into());
    ensure!(
        !program.is_empty(),
        "WAYLAND_BROWSER_DEMO must name an executable"
    );

    if env::var_os("WAYLAND_BROWSER_WORKSPACE").is_some_and(|value| value == "1") {
        let root = env::var_os("SUBTRACT_WORKSPACE_DIR").unwrap_or_else(|| "/workspace".into());
        let root = Path::new(&root);
        ensure!(
            root.is_dir(),
            "workspace directory is missing: {}",
            root.display()
        );
        let mut editor = Command::new(program);
        editor.arg("scene-editor").current_dir(root);
        let mut terminal = Command::new("foot");
        terminal
            .args([
                "--title=Terminal",
                "--app-id=com.subtractos.Terminal",
                "/bin/sh",
            ])
            .current_dir(root);
        return Ok(vec![
            spawn(editor, "Editor", runtime, socket, false)?,
            spawn(terminal, "Terminal", runtime, socket, false)?,
        ]);
    }

    ["notes", "reference"]
        .into_iter()
        .chain(editor.then_some("scene-editor"))
        .map(|name| {
            let mut command = Command::new(&program);
            command.arg(name);
            spawn(command, name, runtime, socket, true)
        })
        .collect()
}

fn spawn(
    mut command: Command,
    name: &'static str,
    runtime: &Path,
    socket: &Path,
    essential: bool,
) -> Result<AppProcess> {
    let child = command
        .env("XDG_RUNTIME_DIR", runtime)
        .env("WAYLAND_DISPLAY", socket)
        .env("XDG_SESSION_TYPE", "wayland")
        .env_remove("DISPLAY")
        .env_remove("XAUTHORITY")
        .spawn()
        .with_context(|| format!("launch {name} on Wayland"))?;
    Ok(AppProcess {
        name,
        child,
        essential,
        exited: false,
    })
}
