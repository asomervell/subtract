//! Main-thread Swift entry points for the packaged macOS app.

use std::{cell::RefCell, num::NonZeroU16, panic};

use anyhow::{Context, Result};
use winit::{
    application::ApplicationHandler,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, EventLoopProxy},
    window::WindowId,
};

use crate::{session::Event, workspace::Workspace};

thread_local! {
    static PAIRING_EVENTS: RefCell<Option<EventLoopProxy<Event>>> = const { RefCell::new(None) };
}

// SAFETY: The pilot header declares the same C ABI and uniquely names this entry point.
#[unsafe(no_mangle)]
pub extern "C" fn subtract_workspace_run(on_ready: extern "C" fn()) -> i32 {
    match panic::catch_unwind(|| run(on_ready)) {
        Ok(Ok(())) => 0,
        Ok(Err(error)) => {
            eprintln!("Subtract Workspace: {error:#}");
            1
        }
        Err(_) => 1,
    }
}

// SAFETY: The pilot header declares the same C ABI and uniquely names this entry point.
#[unsafe(no_mangle)]
pub extern "C" fn subtract_workspace_connected(port: u16) {
    if let Some(port) = NonZeroU16::new(port) {
        PAIRING_EVENTS.with_borrow(|proxy| {
            if let Some(proxy) = proxy {
                let _ = proxy.send_event(Event::PilotConnected(port));
            }
        });
    }
}

fn run(on_ready: extern "C" fn()) -> Result<()> {
    let event_loop = crate::event_loop()?;
    let proxy = event_loop.create_proxy();
    PAIRING_EVENTS.with_borrow_mut(|slot| *slot = Some(proxy.clone()));
    let mut pilot = Pilot {
        on_ready: Some(on_ready),
        proxy,
        workspace: None,
    };
    let result = event_loop.run_app(&mut pilot);
    PAIRING_EVENTS.with_borrow_mut(|slot| *slot = None);
    result.context("run the native event loop")?;
    pilot.workspace.map_or(Ok(()), Workspace::finish)
}

struct Pilot {
    on_ready: Option<extern "C" fn()>,
    proxy: EventLoopProxy<Event>,
    workspace: Option<Workspace>,
}

impl ApplicationHandler<Event> for Pilot {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(on_ready) = self.on_ready.take() {
            on_ready();
        } else if let Some(workspace) = &mut self.workspace {
            workspace.resumed(event_loop);
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: Event) {
        match event {
            Event::PilotConnected(port) if self.workspace.is_none() => {
                let mut workspace =
                    Workspace::new(format!("http://127.0.0.1:{port}"), self.proxy.clone());
                workspace.resumed(event_loop);
                self.workspace = Some(workspace);
            }
            Event::PilotConnected(_) => {}
            event => {
                if let Some(workspace) = &mut self.workspace {
                    workspace.user_event(event_loop, event);
                }
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if let Some(workspace) = &mut self.workspace {
            workspace.window_event(event_loop, id, event);
        }
    }

    fn exiting(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(workspace) = &mut self.workspace {
            workspace.exiting(event_loop);
        }
    }
}
