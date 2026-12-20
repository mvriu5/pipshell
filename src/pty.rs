use std::{
    io::{ErrorKind, Read, Write},
    path::Path,
    sync::{Arc, Mutex},
    thread,
};

use anyhow::{Context, Result};
use async_channel::{Receiver, Sender};
use portable_pty::{ChildKiller, CommandBuilder, PtySize, native_pty_system};

pub enum Event {
    Output(Vec<u8>),
    Exit(String),
}

enum Input {
    Write(Vec<u8>),
    Resize(PtySize),
}

type KillHandle = Box<dyn ChildKiller + Send + Sync>;

pub struct Session {
    input: Sender<Input>,
    output: Sender<Event>,
    killer: Arc<Mutex<Option<KillHandle>>>,
}

fn size(rows: u16, cols: u16) -> PtySize {
    PtySize {
        rows: rows.max(1),
        cols: cols.max(1),
        pixel_width: 0,
        pixel_height: 0,
    }
}

impl Session {
    pub fn start(
        cwd: Option<&Path>,
        location: &Path,
        rows: u16,
        cols: u16,
    ) -> Result<(Self, Receiver<Event>)> {
        let pair = native_pty_system().openpty(size(rows, cols))?;
        let mut reader = pair.master.try_clone_reader()?;
        let mut writer = pair.master.take_writer()?;
        let mut command = CommandBuilder::new("powershell.exe");
        command.env("TERM", "xterm-256color");
        command.env("COLORTERM", "truecolor");

        if let Some(dir) = cwd.filter(|d| d.is_absolute() && d.is_dir()) {
            command.cwd(dir);
            command.env("PIPSHELL_START", dir);
        }
        command.env("PIPSHELL_LOCATION", location);
        command.arg("-NoLogo");
        command.arg("-NoExit");
        command.arg("-Command");
        #[cfg(test)]
        command.arg(concat!(
            "Set-PSReadLineOption -HistorySaveStyle SaveNothing -ErrorAction SilentlyContinue; ",
            include_str!("prompt.ps1")
        ));
        #[cfg(not(test))]
        command.arg(include_str!("prompt.ps1"));
        let mut child = pair
            .slave
            .spawn_command(command)
            .context("Starting PowerShell")?;
        drop(pair.slave);
        let killer = Arc::new(Mutex::new(Some(child.clone_killer())));
        let (input, commands) = async_channel::unbounded();
        let (output, events) = async_channel::bounded(64);
        let session = Self {
            input: input.clone(),
            output: output.clone(),
            killer: killer.clone(),
        };

        // A busy shell can block both writes and resizes. Keep these off the UI thread.
        thread::Builder::new()
            .name("pty-input".into())
            .spawn(move || {
                while let Ok(command) = commands.recv_blocking() {
                    match command {
                        Input::Write(bytes) => {
                            if writer.write_all(&bytes).is_err() {
                                break;
                            }
                        }
                        Input::Resize(size) => {
                            let _ = pair.master.resize(size);
                        }
                    }
                }
            })?;

        let stream = output.clone();
        let pump = thread::Builder::new()
            .name("pty-output".into())
            .spawn(move || {
                let mut buffer = [0; 16 * 1024];
                loop {
                    match reader.read(&mut buffer) {
                        Ok(0) => break,
                        Ok(n) => {
                            // Keep draining during ConPTY shutdown, even if the tab is gone.
                            if !stream.is_closed() {
                                let _ = stream.send_blocking(Event::Output(buffer[..n].to_vec()));
                            }
                        }
                        Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                        Err(_) => break,
                    }
                }
            })?;

        thread::Builder::new()
            .name("pty-wait".into())
            .spawn(move || {
                let result = child.wait();
                killer.lock().unwrap().take();
                // Release the master to signal EOF on Windows, then flush the last
                // output before the UI receives the exit status.
                input.close();
                let _ = pump.join();
                let message = match result {
                    Ok(status) => format!("Exit {}", status.exit_code()),
                    Err(error) => error.to_string(),
                };
                let _ = output.send_blocking(Event::Exit(message));
                output.close();
            })?;
        Ok((session, events))
    }

    pub fn write(&self, bytes: Vec<u8>) {
        let _ = self.input.try_send(Input::Write(bytes));
    }

    pub fn resize(&self, rows: u16, cols: u16) {
        let _ = self.input.try_send(Input::Resize(size(rows, cols)));
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.output.close();
        self.input.close();
        if let Some(mut killer) = self.killer.lock().unwrap().take() {
            let _ = killer.kill();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn streams_shell_output_before_exit() -> Result<()> {
        let script = "Write-Output ('PIPSHELL_' + 'OK')\rexit 0\r";
        let (mut tab, events) = crate::terminal::Tab::new(1, Default::default(), (24, 80));
        let events = events.expect("shell launch");
        tab.resize((30, 100));
        tab.send(script.as_bytes().to_vec());
        let deadline = Instant::now() + Duration::from_secs(15);
        let mut bytes = Vec::new();
        loop {
            assert!(
                Instant::now() < deadline,
                "Timed out: {}",
                String::from_utf8_lossy(&bytes)
            );
            match events.try_recv() {
                Ok(Event::Output(chunk)) => {
                    bytes.extend_from_slice(&chunk);
                    tab.receive(Event::Output(chunk));
                }
                Ok(Event::Exit(status)) => {
                    assert_eq!(status, "Exit 0");
                    let text = String::from_utf8_lossy(&bytes);
                    assert!(text.contains("PIPSHELL_OK"), "{text:?}");
                    return Ok(());
                }
                Err(async_channel::TryRecvError::Empty) => thread::sleep(Duration::from_millis(10)),
                Err(e) => return Err(e.into()),
            }
        }
    }
}
