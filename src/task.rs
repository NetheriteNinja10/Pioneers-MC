//! Background work per instance, with a bounded log the window polls.

use crate::core::Cancel;
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};

pub trait Reporter: Send + Sync {
    fn stage(&self, name: &str);
    fn frac(&self, f: f64);
    fn log(&self, line: String);
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum State {
    #[default]
    Preparing,
    Running,
    Done,
    Failed,
}

/// Kept small on purpose: the whole log also goes to a file.
const MAX_LINES: usize = 3000;

#[derive(Default)]
struct Inner {
    state: State,
    stage: String,
    frac: f64,
    lines: VecDeque<String>,
    base: usize,
    error: Option<String>,
}

pub struct Task {
    pub cancel: Cancel,
    inner: Mutex<Inner>,
}

pub struct Snapshot {
    pub state: State,
    pub stage: String,
    pub frac: f64,
    /// Lines after `since`.
    pub lines: Vec<String>,
    pub next: usize,
    pub error: Option<String>,
}

impl Task {
    fn new() -> Task {
        Task { cancel: Cancel::default(), inner: Mutex::new(Inner::default()) }
    }

    pub fn set_running(&self) {
        self.inner.lock().unwrap().state = State::Running;
    }

    pub fn finish(&self, error: Option<String>) {
        let mut i = self.inner.lock().unwrap();
        i.state = if error.is_some() { State::Failed } else { State::Done };
        i.error = error;
    }

    /// Stops preparing, or kills the running game.
    pub fn kill(&self) {
        self.cancel.cancel();
    }

    pub fn active(&self) -> bool {
        matches!(self.inner.lock().unwrap().state, State::Preparing | State::Running)
    }

    pub fn snapshot(&self, since: usize) -> Snapshot {
        let i = self.inner.lock().unwrap();
        let skip = since.saturating_sub(i.base).min(i.lines.len());
        Snapshot {
            state: i.state,
            stage: i.stage.clone(),
            frac: i.frac,
            lines: i.lines.iter().skip(skip).cloned().collect(),
            next: i.base + i.lines.len(),
            error: i.error.clone(),
        }
    }
}

impl Reporter for Task {
    fn stage(&self, name: &str) {
        let mut i = self.inner.lock().unwrap();
        i.stage = name.to_string();
        i.frac = 0.0;
    }
    fn frac(&self, f: f64) {
        self.inner.lock().unwrap().frac = f.clamp(0.0, 1.0);
    }
    fn log(&self, line: String) {
        let mut i = self.inner.lock().unwrap();
        i.lines.push_back(line);
        while i.lines.len() > MAX_LINES {
            i.lines.pop_front();
            i.base += 1;
        }
    }
}

#[derive(Default)]
pub struct Manager {
    by_instance: Mutex<HashMap<String, Arc<Task>>>,
}

impl Manager {
    /// A new task, or `Err` with the running one when the instance is busy.
    pub fn start(&self, instance: &str) -> Result<Arc<Task>, Arc<Task>> {
        let mut m = self.by_instance.lock().unwrap();
        if let Some(t) = m.get(instance) {
            if t.active() {
                return Err(t.clone());
            }
        }
        let t = Arc::new(Task::new());
        m.insert(instance.to_string(), t.clone());
        Ok(t)
    }

    pub fn for_instance(&self, instance: &str) -> Option<Arc<Task>> {
        self.by_instance.lock().unwrap().get(instance).cloned()
    }

    pub fn busy(&self, instance: &str) -> bool {
        self.for_instance(instance).is_some_and(|t| t.active())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_task_per_instance_and_bounded_log() {
        let m = Manager::default();
        let t = m.start("a").ok().unwrap();
        assert!(m.start("a").is_err());
        assert!(m.start("b").is_ok());
        for n in 0..MAX_LINES + 10 {
            t.log(n.to_string());
        }
        let s = t.snapshot(0);
        assert_eq!((s.lines.len(), s.next), (MAX_LINES, MAX_LINES + 10));
        assert_eq!(t.snapshot(s.next - 1).lines.len(), 1);
        t.finish(None);
        assert!(m.start("a").is_ok());
    }
}
