//! Preparing in the background and running the game.

use super::logfmt::LogFormatter;
use super::{official, Launcher};
use crate::core::{command, Cancel};
use crate::task::{Reporter, Task};
use anyhow::{anyhow, Result};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::process::Stdio;
use std::sync::mpsc;
use std::sync::Arc;
use std::time::Duration;

/// A step that runs before preparing (unpacking a modpack).
pub type Pre = Box<dyn FnOnce(&Cancel, &dyn Reporter) -> Result<()> + Send>;

fn quoted(args: &[String]) -> String {
    args.iter().map(|a| if a.is_empty() || a.contains([' ', '\t']) { format!("{a:?}") } else { a.clone() }).collect::<Vec<_>>().join(" ")
}

impl Launcher {
    /// Deletes an instance, and its profile in the Minecraft Launcher if it has one.
    pub fn delete(&self, id: &str) -> Result<()> {
        // Take our own files out of a linked instance's folder; the rest stays.
        let i = self.store.get(id)?;
        if i.linked() {
            crate::client::remove(&self.store.game_dir(id), crate::client::LINKED_STATE_FILE)?;
        }
        self.store.delete(id)?;
        official::forget(id);
        Ok(())
    }

    /// Prepares an instance and, when `play`, starts the game. If the instance
    /// is busy the existing task is returned with `false`.
    pub fn start(self: &Arc<Self>, reference: &str, play: bool) -> Result<(Arc<Task>, bool)> {
        self.start_with(reference, play, None)
    }

    pub(super) fn start_with(self: &Arc<Self>, reference: &str, play: bool, pre: Option<Pre>) -> Result<(Arc<Task>, bool)> {
        let instance = self.store.find(reference)?;
        let task = match self.tasks.start(&instance.id) {
            Ok(t) => t,
            Err(busy) => return Ok((busy, false)),
        };
        let (l, t, id) = (self.clone(), task.clone(), instance.id);
        std::thread::spawn(move || {
            let result = l.run(&t, &id, play, pre);
            // The version lists are only needed while choosing.
            l.loaders.forget();
            match result {
                Err(_) if t.cancel.cancelled() => {
                    t.log("Cancelled.".into());
                    t.finish(None);
                }
                Err(e) => {
                    t.log(format!("ERROR: {e:#}"));
                    t.finish(Some(format!("{e:#}")));
                }
                Ok(()) => t.finish(None),
            }
        });
        Ok((task, true))
    }

    fn run(&self, task: &Task, id: &str, play: bool, pre: Option<Pre>) -> Result<()> {
        let mut instance = self.store.get(id)?;
        if let Some(pre) = pre {
            pre(&task.cancel, task)?;
        }
        self.update_pack(&task.cancel, &mut instance, task)?;
        let plan = self.prepare(&task.cancel, &mut instance, task)?;
        if !play {
            task.stage("Ready");
            task.frac(1.0);
            return Ok(());
        }
        task.cancel.check()?;
        if self.config().official_launcher {
            match official::unsupported(&plan.dir, &instance) {
                Some(why) => task.log(format!("Playing offline: the Minecraft Launcher cannot run this instance, {why}.")),
                None => {
                    official::hand_over(self, &instance, task)?;
                    instance.last_played = chrono::Utc::now();
                    let _ = self.store.save(&instance);
                    task.stage("Continue in the Minecraft Launcher");
                    task.frac(1.0);
                    return Ok(());
                }
            }
        }
        task.stage("Running Minecraft");
        task.log(format!("$ {} {}", plan.java.display(), quoted(&plan.args)));
        instance.last_played = chrono::Utc::now();
        let _ = self.store.save(&instance);

        let log_dir = self.store.dir.join(id).join("logs");
        let _ = fs::create_dir_all(&log_dir);
        let mut log_file = fs::File::create(log_dir.join("launcher-latest.log")).ok();

        let mut child = command(&plan.java)
            .args(&plan.args)
            .current_dir(&plan.dir)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| anyhow!("cannot start Java: {e}"))?;
        task.set_running();

        // A bounded queue: a chatty game cannot grow the launcher's memory.
        let (tx, rx) = mpsc::sync_channel::<(usize, String)>(256);
        let streams: [Option<Box<dyn Read + Send>>; 2] = [
            child.stdout.take().map(|s| Box::new(s) as Box<dyn Read + Send>),
            child.stderr.take().map(|s| Box::new(s) as Box<dyn Read + Send>),
        ];
        for (n, stream) in streams.into_iter().flatten().enumerate() {
            let tx = tx.clone();
            std::thread::Builder::new().stack_size(128 * 1024).spawn(move || {
                let mut reader = BufReader::new(stream);
                let mut raw = Vec::new();
                loop {
                    raw.clear();
                    // Cap a single line so a newline-free flood stays bounded.
                    match (&mut reader).take(1 << 20).read_until(b'\n', &mut raw) {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {
                            let line = String::from_utf8_lossy(&raw).trim_end_matches(['\r', '\n']).to_string();
                            if tx.send((n, line)).is_err() {
                                break;
                            }
                        }
                    }
                }
            })?;
        }
        drop(tx);

        let mut formatters = [LogFormatter::default(), LogFormatter::default()];
        let mut take = |(n, line): (usize, String)| {
            if let Some(f) = log_file.as_mut() {
                let _ = writeln!(f, "{line}");
            }
            for l in formatters[n].feed(&line) {
                task.log(l);
            }
        };
        let mut stopped = false;
        let status = loop {
            match rx.recv_timeout(Duration::from_millis(200)) {
                Ok(m) => take(m),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => std::thread::sleep(Duration::from_millis(200)),
            }
            if task.cancel.cancelled() && !stopped {
                stopped = true;
                let _ = child.kill();
            }
            if let Some(status) = child.try_wait()? {
                // Stray children may keep the pipes open: do not wait long.
                let deadline = std::time::Instant::now() + Duration::from_secs(3);
                while std::time::Instant::now() < deadline {
                    match rx.recv_timeout(Duration::from_millis(100)) {
                        Ok(m) => take(m),
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                }
                break status;
            }
        };
        if stopped {
            task.log("Minecraft was stopped.".into());
            return Ok(());
        }
        let code = status.code().unwrap_or(-1);
        task.log(format!("Minecraft exited with code {code}"));
        if !status.success() {
            return Err(anyhow!("Minecraft exited with code {code}"));
        }
        Ok(())
    }
}
