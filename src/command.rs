use std::io::{self, BufRead, BufReader, Read};
use std::os::fd::AsRawFd;
use std::os::unix::process::CommandExt;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

const MAX_COMMAND_OUTPUT_CHARS: usize = 4_000;

static BACKEND: AtomicBool = AtomicBool::new(false);
static SIGNAL: AtomicI32 = AtomicI32::new(0);
static CANCELLED: AtomicBool = AtomicBool::new(false);

extern "C" fn termination_signal(signal: libc::c_int) {
    SIGNAL.store(signal, Ordering::Relaxed);
}

pub(crate) fn enable_backend() {
    BACKEND.store(true, Ordering::Relaxed);
    // SAFETY: the handler only stores a lock-free atomic value. Installed once,
    // before the backend starts worker threads; GTK never uses this path.
    unsafe {
        libc::signal(
            libc::SIGTERM,
            termination_signal as *const () as libc::sighandler_t,
        );
        libc::signal(
            libc::SIGINT,
            termination_signal as *const () as libc::sighandler_t,
        );
        libc::prctl(libc::PR_SET_CHILD_SUBREAPER, 1, 0, 0, 0);
    }
}

pub(crate) fn cancel() {
    CANCELLED.store(true, Ordering::Relaxed);
}

pub(crate) fn stdout_closed() -> bool {
    let mut poll = libc::pollfd {
        fd: libc::STDOUT_FILENO,
        events: 0,
        revents: 0,
    };
    // SAFETY: poll borrows one initialized descriptor record for this call.
    unsafe {
        libc::poll(&mut poll, 1, 0);
    }
    poll.revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0
}
pub(crate) fn cancellation_status() -> Option<u8> {
    let signal = SIGNAL.load(Ordering::Relaxed);
    if signal != 0 {
        Some((128 + signal) as u8)
    } else if CANCELLED.load(Ordering::Relaxed) {
        Some(130)
    } else {
        None
    }
}

fn nonblocking(stream: &impl AsRawFd) -> io::Result<()> {
    // SAFETY: fcntl operates on the borrowed, live pipe descriptor.
    let flags = unsafe { libc::fcntl(stream.as_raw_fd(), libc::F_GETFL) };
    if flags < 0
        || unsafe { libc::fcntl(stream.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn drain(
    stream: &mut impl Read,
    output: &mut Vec<u8>,
    logs: Option<&mpsc::Sender<String>>,
) -> io::Result<()> {
    let mut buffer = [0; 8192];
    // Bound each pass so a noisy child cannot delay cancellation indefinitely.
    for _ in 0..32 {
        match stream.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => {
                output.extend_from_slice(&buffer[..n]);
                if let Some(logs) = logs {
                    send_log_lines(logs, &buffer[..n]);
                }
            }
            Err(err) if err.kind() == io::ErrorKind::WouldBlock => break,
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(err),
        }
    }
    Ok(())
}

fn run_backend_command(
    command: &mut Command,
    description: &str,
    logs: Option<&mpsc::Sender<String>>,
) -> Result<Output, String> {
    if cancellation_status().is_some() {
        return Err("cancelled".into());
    }
    if let Some(logs) = logs {
        let _ = logs.send(format!("$ {description}"));
    }
    let mut child = command
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| {
            if err.kind() == io::ErrorKind::NotFound {
                format!("missing_dependency: failed to run {description}: {err}")
            } else {
                format!("failed to run {description}: {err}")
            }
        })?;
    let group = child.id() as i32;
    let mut stdout = child.stdout.take().expect("piped stdout");
    let mut stderr = child.stderr.take().expect("piped stderr");
    let mut out = Vec::new();
    let mut err = Vec::new();
    let result = (|| {
        nonblocking(&stdout)
            .and_then(|()| nonblocking(&stderr))
            .map_err(|e| e.to_string())?;
        loop {
            drain(&mut stdout, &mut out, None)
                .and_then(|()| drain(&mut stderr, &mut err, logs))
                .map_err(|e| e.to_string())?;
            if cancellation_status().is_some() {
                return Err("cancelled".to_owned());
            }
            // Observe exit without reaping: retain the PID until group cleanup,
            // so its process-group ID cannot be reused by an unrelated process.
            let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
            let waited = unsafe {
                libc::waitid(
                    libc::P_PID,
                    child.id(),
                    &mut info,
                    libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
                )
            };
            if waited < 0 {
                return Err(io::Error::last_os_error().to_string());
            }
            if unsafe { info.si_pid() } != 0 {
                return Ok(());
            }
            thread::sleep(Duration::from_millis(20));
        }
    })();
    // Each operation owns this process group. Also close descendants' inherited
    // pipes after normal leader exit; no reader threads can remain blocked.
    // SAFETY: negative PID addresses only the group created for this child.
    unsafe {
        libc::kill(-group, libc::SIGKILL);
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    // As a subreaper, also reap descendants adopted from this process group.
    loop {
        let waited = unsafe { libc::waitpid(-group, std::ptr::null_mut(), 0) };
        if waited < 0 && io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
            continue;
        }
        if waited < 0 {
            break;
        }
    }
    drain(&mut stdout, &mut out, None).map_err(|e| e.to_string())?;
    drain(&mut stderr, &mut err, logs).map_err(|e| e.to_string())?;
    let output = Output {
        status: {
            result?;
            status
        },
        stdout: out,
        stderr: err,
    };
    if output.status.success() {
        Ok(output)
    } else {
        Err(command_failure(description, &output))
    }
}

pub(crate) fn run_command_with_logs(
    command: &mut Command,
    description: &str,
    logs: Option<&mpsc::Sender<String>>,
) -> Result<Output, String> {
    if BACKEND.load(std::sync::atomic::Ordering::Relaxed) {
        return run_backend_command(command, description, logs);
    }
    let Some(logs) = logs else {
        return run_command_buffered(command, description);
    };

    let output = run_command_streaming(command, description, logs)?;

    if output.status.success() {
        Ok(output)
    } else {
        Err(command_failure(description, &output))
    }
}

fn run_command_buffered(command: &mut Command, description: &str) -> Result<Output, String> {
    let output = command
        .output()
        .map_err(|err| format!("failed to run {description}: {err}"))?;

    if output.status.success() {
        Ok(output)
    } else {
        Err(command_failure(description, &output))
    }
}

fn run_command_streaming(
    command: &mut Command,
    description: &str,
    logs: &mpsc::Sender<String>,
) -> Result<Output, String> {
    let _ = logs.send(format!("$ {description}"));

    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| format!("failed to run {description}: {err}"))?;

    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| format!("failed to capture stdout for {description}"))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| format!("failed to capture stderr for {description}"))?;

    let stdout_reader = thread::spawn(move || read_command_stream(stdout, None));
    let stderr_logs = logs.clone();
    let stderr_reader = thread::spawn(move || read_command_stream(stderr, Some(stderr_logs)));

    let status = child
        .wait()
        .map_err(|err| format!("failed to wait for {description}: {err}"))?;
    let stdout = stdout_reader
        .join()
        .map_err(|_| format!("failed to read stdout for {description}"))?
        .map_err(|err| format!("failed to read stdout for {description}: {err}"))?;
    let stderr = stderr_reader
        .join()
        .map_err(|_| format!("failed to read stderr for {description}"))?
        .map_err(|err| format!("failed to read stderr for {description}: {err}"))?;

    Ok(Output {
        status,
        stdout,
        stderr,
    })
}

fn read_command_stream<R: Read>(
    stream: R,
    logs: Option<mpsc::Sender<String>>,
) -> io::Result<Vec<u8>> {
    let mut reader = BufReader::new(stream);
    let mut output = Vec::new();

    loop {
        let mut chunk = Vec::new();
        match reader.read_until(b'\n', &mut chunk) {
            Ok(0) => break,
            Ok(_) => {
                output.extend_from_slice(&chunk);
                if let Some(logs) = &logs {
                    send_log_lines(logs, &chunk);
                }
            }
            Err(err) => return Err(err),
        }
    }

    Ok(output)
}

fn send_log_lines(logs: &mpsc::Sender<String>, chunk: &[u8]) {
    let text = String::from_utf8_lossy(chunk);

    for line in text.split(['\n', '\r']).map(str::trim) {
        if line.is_empty() {
            continue;
        }

        let _ = logs.send(truncate_log_line(line, 240));
    }
}

fn truncate_log_line(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }

    let mut truncated = text
        .chars()
        .take(max_chars.saturating_sub(3))
        .collect::<String>();
    truncated.push_str("...");
    truncated
}

fn command_failure(description: &str, output: &Output) -> String {
    let mut message = format!("{description} failed with {}", output.status);
    append_output(&mut message, "stdout", &output.stdout);
    append_output(&mut message, "stderr", &output.stderr);
    message
}

fn append_output(message: &mut String, label: &str, output: &[u8]) {
    let text = String::from_utf8_lossy(output);
    let text = text.trim();

    if text.is_empty() {
        return;
    }

    message.push_str("\n\n");
    message.push_str(label);
    message.push_str(":\n");
    message.push_str(&truncate(text, MAX_COMMAND_OUTPUT_CHARS));
}

fn truncate(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }

    let mut truncated = text.chars().take(max_chars).collect::<String>();
    truncated.push_str("\n...");
    truncated
}

#[cfg(test)]
mod tests {
    use super::truncate_log_line;

    #[test]
    fn truncates_log_lines_without_adding_lines() {
        assert_eq!(truncate_log_line("abcdef", 6), "abcdef");
        assert_eq!(truncate_log_line("abcdef", 5), "ab...");
        assert!(!truncate_log_line("abcdef", 5).contains('\n'));
    }
}
