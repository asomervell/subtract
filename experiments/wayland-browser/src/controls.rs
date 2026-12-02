use std::{
    io,
    os::fd::{AsFd, OwnedFd},
    sync::Arc,
    time::Duration,
};

use smithay::reexports::rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    io::{Errno, read, write},
    pipe::{PipeFlags, pipe_with},
};
use tokio::sync::mpsc;

use crate::session::Control;

#[derive(Clone)]
pub(crate) struct ControlSender {
    queue: mpsc::Sender<Control>,
    wake: Arc<OwnedFd>,
}

pub(crate) struct ControlReceiver {
    pub queue: mpsc::Receiver<Control>,
    wake: OwnedFd,
}

pub(crate) fn channel() -> io::Result<(ControlSender, ControlReceiver)> {
    let (read, write) = pipe_with(PipeFlags::NONBLOCK | PipeFlags::CLOEXEC)?;
    let (sender, receiver) = mpsc::channel(256);
    Ok((
        ControlSender {
            queue: sender,
            wake: Arc::new(write),
        },
        ControlReceiver {
            queue: receiver,
            wake: read,
        },
    ))
}

impl ControlSender {
    pub(crate) async fn send(
        &self,
        control: Control,
    ) -> Result<(), mpsc::error::SendError<Control>> {
        self.queue.send(control).await?;
        // A full pipe already makes the reader ready. The queue stores the actual input.
        let _ = write(self.wake.as_ref(), &[1]);
        Ok(())
    }
}

impl ControlReceiver {
    pub(crate) fn clear_wake(&self) -> io::Result<()> {
        let mut bytes = [0; 256];
        loop {
            match read(&self.wake, &mut bytes) {
                Ok(0) | Err(Errno::AGAIN) => return Ok(()),
                Ok(_) | Err(Errno::INTR) => {}
                Err(error) => return Err(error.into()),
            }
        }
    }

    pub(crate) fn wait(
        &self,
        clients: &impl AsFd,
        listener: &impl AsFd,
        elapsed: Duration,
    ) -> io::Result<()> {
        let mut sources = [
            PollFd::new(clients, PollFlags::IN),
            PollFd::new(listener, PollFlags::IN),
            PollFd::new(&self.wake, PollFlags::IN),
        ];
        let timeout = Timespec {
            tv_sec: elapsed.as_secs() as _,
            tv_nsec: elapsed.subsec_nanos().into(),
        };
        match poll(&mut sources, Some(&timeout)) {
            Ok(_) | Err(Errno::INTR) => Ok(()),
            Err(error) => Err(error.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn queuing_input_makes_the_wayland_poll_ready() {
        let (sender, mut receiver) = channel().expect("create control channel");
        sender
            .send(Control::Detach(7))
            .await
            .expect("queue control");

        let mut sources = [PollFd::new(&receiver.wake, PollFlags::IN)];
        assert_eq!(poll(&mut sources, Some(&Timespec::default())), Ok(1));
        receiver.clear_wake().expect("drain wake byte");
        assert!(matches!(receiver.queue.try_recv(), Ok(Control::Detach(7))));
        assert_eq!(poll(&mut sources, Some(&Timespec::default())), Ok(0));
    }
}
