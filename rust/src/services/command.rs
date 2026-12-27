//! Exécution de commandes système contrôlées (jamais via un shell).
use crate::config::Settings;
use std::collections::HashMap;
use std::process::Stdio;
use std::time::{Duration, Instant};
use tokio::io::AsyncWriteExt;

#[derive(Debug, Clone)]
pub struct CommandResult {
    #[allow(dead_code)]
    pub args: Vec<String>,
    pub returncode: i32,
    pub stdout: String,
    pub stderr: String,
    #[allow(dead_code)]
    pub duration: f64,
    pub timed_out: bool,
}

impl CommandResult {
    pub fn ok(&self) -> bool {
        self.returncode == 0 && !self.timed_out
    }
    pub fn output(&self) -> String {
        let mut out = self.stdout.clone();
        if !self.stderr.is_empty() {
            out.push('\n');
            out.push_str(&self.stderr);
        }
        out
    }
}

pub fn sudo_prefix(settings: &Settings) -> Vec<String> {
    if settings.use_sudo {
        vec!["sudo".into(), "-n".into()]
    } else {
        Vec::new()
    }
}

/// Commande vers un helper root contrôlé (`/usr/local/sbin/nova-*`).
pub fn helper_command(settings: &Settings, name: &str, args: &[&str]) -> Vec<String> {
    let path = format!("{}/{}", settings.helper_dir.trim_end_matches('/'), name);
    let mut cmd = sudo_prefix(settings);
    cmd.push(path);
    cmd.extend(args.iter().map(|a| a.to_string()));
    cmd
}

#[allow(dead_code)]
pub fn privileged_command(settings: &Settings, args: &[&str]) -> Vec<String> {
    let mut cmd = sudo_prefix(settings);
    cmd.extend(args.iter().map(|a| a.to_string()));
    cmd
}

pub fn base_env(extra: Option<&HashMap<String, String>>) -> HashMap<String, String> {
    let mut env: HashMap<String, String> = HashMap::new();
    env.insert("PATH".into(), "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin".into());
    env.insert("LC_ALL".into(), "C.UTF-8".into());
    env.insert("LANG".into(), "C.UTF-8".into());
    env.insert("TERM".into(), "dumb".into());
    if let Ok(home) = std::env::var("HOME") {
        if !home.is_empty() {
            env.insert("HOME".into(), home);
        }
    }
    if let Some(extra) = extra {
        for (k, v) in extra {
            env.insert(k.clone(), v.clone());
        }
    }
    env
}

/// Exécute une commande sans shell et retourne le résultat complet (version asynchrone).
pub async fn run_command(
    args: &[String],
    timeout: f64,
    input_data: Option<&str>,
    env: Option<&HashMap<String, String>>,
) -> CommandResult {
    let start = Instant::now();
    if args.is_empty() {
        return CommandResult {
            args: Vec::new(),
            returncode: 1,
            stdout: String::new(),
            stderr: "Commande vide".into(),
            duration: 0.0,
            timed_out: false,
        };
    }
    let mut cmd = tokio::process::Command::new(&args[0]);
    cmd.args(&args[1..])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(if input_data.is_some() { Stdio::piped() } else { Stdio::null() })
        .env_clear()
        .envs(base_env(env))
        .kill_on_drop(true);
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(err) => {
            let code = match err.kind() {
                std::io::ErrorKind::NotFound => 127,
                std::io::ErrorKind::PermissionDenied => 126,
                _ => 1,
            };
            let prefix = if code == 127 { "Commande introuvable" } else if code == 126 { "Permission refusée" } else { "Erreur" };
            return CommandResult {
                args: args.to_vec(),
                returncode: code,
                stdout: String::new(),
                stderr: format!("{prefix} : {err}"),
                duration: start.elapsed().as_secs_f64(),
                timed_out: false,
            };
        }
    };
    if let Some(data) = input_data {
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(data.as_bytes()).await;
            let _ = stdin.shutdown().await;
        }
    }
    match tokio::time::timeout(Duration::from_secs_f64(timeout.max(0.001)), child.wait_with_output()).await {
        Ok(Ok(output)) => CommandResult {
            args: args.to_vec(),
            returncode: output.status.code().unwrap_or(1),
            stdout: String::from_utf8_lossy(&output.stdout).to_string(),
            stderr: String::from_utf8_lossy(&output.stderr).to_string(),
            duration: start.elapsed().as_secs_f64(),
            timed_out: false,
        },
        Ok(Err(err)) => CommandResult {
            args: args.to_vec(),
            returncode: 1,
            stdout: String::new(),
            stderr: format!("Erreur : {err}"),
            duration: start.elapsed().as_secs_f64(),
            timed_out: false,
        },
        Err(_) => {
            // L'enfant est tué automatiquement à la destruction (kill_on_drop).
            CommandResult {
                args: args.to_vec(),
                returncode: 124,
                stdout: String::new(),
                stderr: "Délai d'exécution dépassé".into(),
                duration: start.elapsed().as_secs_f64(),
                timed_out: true,
            }
        }
    }
}

/// Version synchrone (collecteurs en tâche de fond).
pub fn run_command_sync(
    args: &[String],
    timeout: f64,
    input_data: Option<&str>,
    env: Option<&HashMap<String, String>>,
) -> CommandResult {
    use std::io::{Read, Write};
    let start = Instant::now();
    if args.is_empty() {
        return CommandResult {
            args: Vec::new(),
            returncode: 1,
            stdout: String::new(),
            stderr: "Commande vide".into(),
            duration: 0.0,
            timed_out: false,
        };
    }
    let mut cmd = std::process::Command::new(&args[0]);
    cmd.args(&args[1..])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(if input_data.is_some() { Stdio::piped() } else { Stdio::null() })
        .env_clear()
        .envs(base_env(env));
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(err) => {
            let code = match err.kind() {
                std::io::ErrorKind::NotFound => 127,
                std::io::ErrorKind::PermissionDenied => 126,
                _ => 1,
            };
            let prefix = if code == 127 { "Commande introuvable" } else if code == 126 { "Permission refusée" } else { "Erreur" };
            return CommandResult {
                args: args.to_vec(),
                returncode: code,
                stdout: String::new(),
                stderr: format!("{prefix} : {err}"),
                duration: start.elapsed().as_secs_f64(),
                timed_out: false,
            };
        }
    };
    if let Some(data) = input_data {
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(data.as_bytes());
        }
    }
    let mut stdout_pipe = child.stdout.take();
    let mut stderr_pipe = child.stderr.take();
    let out_thread = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(pipe) = stdout_pipe.as_mut() {
            let _ = pipe.read_to_end(&mut buf);
        }
        buf
    });
    let err_thread = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(pipe) = stderr_pipe.as_mut() {
            let _ = pipe.read_to_end(&mut buf);
        }
        buf
    });
    let deadline = start + Duration::from_secs_f64(timeout.max(0.001));
    let mut timed_out = false;
    let returncode = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.code().unwrap_or(1),
            Ok(None) => {
                if Instant::now() >= deadline {
                    timed_out = true;
                    let _ = child.kill();
                    let _ = child.wait();
                    break 124;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(_) => break 1,
        }
    };
    let stdout = String::from_utf8_lossy(&out_thread.join().unwrap_or_default()).to_string();
    let stderr = String::from_utf8_lossy(&err_thread.join().unwrap_or_default()).to_string();
    CommandResult {
        args: args.to_vec(),
        returncode,
        stdout: if timed_out { String::new() } else { stdout },
        stderr: if timed_out { "Délai d'exécution dépassé".into() } else { stderr },
        duration: start.elapsed().as_secs_f64(),
        timed_out,
    }
}

/// Message d'erreur court et lisible (sans exposer de secrets).
pub fn error_summary(result: &CommandResult) -> String {
    let text = if !result.stderr.trim().is_empty() { &result.stderr } else { &result.stdout };
    let lines: Vec<&str> = text.lines().map(|l| l.trim()).filter(|l| !l.is_empty()).take(3).collect();
    if lines.is_empty() {
        format!("Code de sortie {}", result.returncode)
    } else {
        lines.join(" | ")
    }
}
