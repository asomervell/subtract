use std::{
    env,
    path::Path,
    process::{Child, Command},
};

use anyhow::{Context, Result, bail, ensure};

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
        .spawn()
        .with_context(|| format!("launch {name} on Wayland"))?;
    Ok(AppProcess {
        name,
        child,
        essential,
        exited: false,
    })
}
