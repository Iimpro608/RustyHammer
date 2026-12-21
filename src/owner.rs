//! Python scripts (the catalogue export among them) run as child processes; their output is collected line by
//! line.

use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

#[derive(Default)]
pub struct ProcState {
    pub lines: Vec<String>,
    pub exit: Option<i32>,
}

#[derive(Clone)]
pub struct Proc(pub Arc<Mutex<ProcState>>);

impl Proc {
    pub fn done(&self) -> bool {
        self.0.lock().unwrap().exit.is_some()
    }
    pub fn exit(&self) -> Option<i32> {
        self.0.lock().unwrap().exit
    }
    pub fn lines(&self) -> Vec<String> {
        self.0.lock().unwrap().lines.clone()
    }
}

#[cfg(windows)]
fn no_window(c: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    c.creation_flags(CREATE_NO_WINDOW | crate::bg::BELOW_NORMAL_PRIORITY_CLASS);
}
#[cfg(not(windows))]
fn no_window(_: &mut Command) {}

/// Starts `python <script> <args>` with UTF-8 output; WF_* variables of this process pass through.
pub fn spawn(python: &Path, script: &Path, args: &[&str]) -> Result<Proc, String> {
    spawn_env(python, script, args, &[])
}

/// `spawn` with variables of its own on top.
pub fn spawn_env(python: &Path, script: &Path, args: &[&str], env: &[(&str, &Path)]) -> Result<Proc, String> {
    let mut c = Command::new(python);
    c.arg("-u").arg(script).args(args).env("PYTHONIOENCODING", "utf-8").env("PYTHONUTF8", "1");
    for (k, v) in env {
        c.env(k, v);
    }
    if let Some(dir) = script.parent() {
        c.current_dir(dir);
    }
    c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    no_window(&mut c);
    let mut child = c.spawn().map_err(|e| format!("{}: {e}", python.display()))?;
    let state = Arc::new(Mutex::new(ProcState::default()));
    let out = child.stdout.take().unwrap();
    let err = child.stderr.take().unwrap();
    let s1 = state.clone();
    let t1 = crate::bg::spawn(move || {
        for l in BufReader::new(out).lines().map_while(Result::ok) {
            s1.lock().unwrap().lines.push(l);
        }
    });
    let s2 = state.clone();
    let t2 = crate::bg::spawn(move || {
        for l in BufReader::new(err).lines().map_while(Result::ok) {
            s2.lock().unwrap().lines.push(l);
        }
    });
    let s3 = state.clone();
    crate::bg::spawn(move || {
        let code = child.wait().map(|s| s.code().unwrap_or(-1)).unwrap_or(-1);
        let _ = t1.join();
        let _ = t2.join();
        s3.lock().unwrap().exit = Some(code);
    });
    Ok(Proc(state))
}
