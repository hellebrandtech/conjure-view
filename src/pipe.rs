//! The named pipe between a command and the background process.
//!
//! A pipe rather than a localhost port, because a web page cannot reach a pipe.

use std::fs::{File, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tao::event_loop::EventLoopProxy;
use windows::Win32::Foundation::{
    HANDLE, HANDLE_FLAG_INHERIT, HANDLE_FLAGS, HLOCAL, LocalFree, SetHandleInformation,
};
use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows::Win32::Security::{GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser};
use windows::Win32::Storage::FileSystem::{
    FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAGS_AND_ATTRIBUTES, PIPE_ACCESS_DUPLEX,
    SECURITY_IDENTIFICATION,
};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, GetNamedPipeServerProcessId, PIPE_REJECT_REMOTE_CLIENTS,
    PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES,
};
use windows::Win32::System::Threading::{
    CREATE_NO_WINDOW, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::core::{HSTRING, PWSTR};

use crate::Ev;

/// Each Windows user has their own. `CONJURE_PIPE` gives a test its own server, apart from
/// the one in use.
fn path() -> String {
    let name = std::env::var("CONJURE_PIPE")
        .unwrap_or_else(|_| format!("conjure-{}", std::env::var("USERNAME").unwrap_or_default()));
    format!(r"\\.\pipe\{name}")
}

pub const NO_ANSWER: &str = "no answer from the page; it may be frozen";

const ERROR_FILE_NOT_FOUND: i32 = 2;
const ERROR_PIPE_BUSY: i32 = 231;

pub fn request(args: &[String]) -> io::Result<String> {
    let start = args[0] != "quit";
    persist(start, || send(args, start))
}

/// Tries again while the answer is that a server has just stopped.
fn persist(again: bool, mut ask: impl FnMut() -> io::Result<String>) -> io::Result<String> {
    let mut tries = 0;
    loop {
        match ask() {
            Err(e) if again && tries < 10 && e.kind() == io::ErrorKind::NotFound => tries += 1,
            reply => return reply,
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// `NotFound` when there is no server, or it was shutting down and never took the command.
fn send(args: &[String], start: bool) -> io::Result<String> {
    let mut pipe = connect(start)?;
    let cwd = std::env::current_dir()?;
    let mut reply = String::new();
    let talked = writeln!(pipe, "{}", json!({ "args": args, "cwd": cwd }))
        .and_then(|_| BufReader::new(pipe).read_line(&mut reply));
    if talked.is_err() || reply.is_empty() {
        return Err(io::Error::new(io::ErrorKind::NotFound, "conjure stopped"));
    }
    serde_json::from_str(&reply).map_err(io::Error::other)
}

/// The same, for a process that stays up as long as an AI session. A short-lived helper
/// starts the server, so that ending the session's processes does not take it along.
pub fn request_from_session(args: &[String]) -> io::Result<String> {
    persist(true, || match send(args, false) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            keep_handles_private();
            Command::new(std::env::current_exe()?)
                .arg("monitors")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(CREATE_NO_WINDOW.0)
                .status()?;
            // Keeps the server up, and a window ready, for as long as this session runs.
            send(&["hello".into(), std::process::id().to_string()], false)?;
            send(args, false)
        }
        reply => reply,
    })
}

fn connect(start: bool) -> io::Result<File> {
    let give_up = Instant::now() + Duration::from_secs(10);
    let mut started = false;
    loop {
        match OpenOptions::new().read(true).write(true).security_qos_flags(SECURITY_IDENTIFICATION.0).open(path()) {
            Ok(pipe) => return ours(pipe),
            Err(e) if e.raw_os_error() == Some(ERROR_FILE_NOT_FOUND) && !start => {
                return Err(io::Error::new(io::ErrorKind::NotFound, "conjure is not running"));
            }
            Err(e) if e.raw_os_error() == Some(ERROR_FILE_NOT_FOUND) && !started => {
                spawn_server()?;
                started = true;
            }
            Err(e)
                if Instant::now() < give_up
                    && matches!(e.raw_os_error(), Some(ERROR_FILE_NOT_FOUND | ERROR_PIPE_BUSY)) => {}
            other => return other,
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Pipe names are first come, first served, so another user of this PC could sit on ours and
/// read what we send.
fn ours(pipe: File) -> io::Result<File> {
    let mut server = 0;
    unsafe { GetNamedPipeServerProcessId(HANDLE(pipe.as_raw_handle()), &mut server)? };
    match user_of(server) {
        Ok(user) if user == user_of(std::process::id())? => Ok(pipe),
        _ => Err(io::Error::other("another user's program has taken conjure's place")),
    }
}

/// The Windows user a process runs as. A process can let others open it, but cannot
/// change whose it is.
fn user_of(pid: u32) -> io::Result<String> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)?;
        let process = OwnedHandle::from_raw_handle(process.0);
        let mut token = HANDLE::default();
        OpenProcessToken(HANDLE(process.as_raw_handle()), TOKEN_QUERY, &mut token)?;
        let token = OwnedHandle::from_raw_handle(token.0);
        // Room for the struct and the longest id it can point to, aligned for its pointer.
        let mut user = [0u64; 16];
        let size = size_of_val(&user) as u32;
        GetTokenInformation(
            HANDLE(token.as_raw_handle()), TokenUser, Some(user.as_mut_ptr().cast()), size, &mut 0,
        )?;
        let mut text = PWSTR::null();
        ConvertSidToStringSidW((*user.as_ptr().cast::<TOKEN_USER>()).User.Sid, &mut text)?;
        let id = text.to_hstring().to_string();
        let _ = LocalFree(Some(HLOCAL(text.0.cast())));
        Ok(id)
    }
}

/// Otherwise the server inherits our output pipe and whoever ran us waits on it forever.
fn keep_handles_private() {
    for handle in [io::stdout().as_raw_handle(), io::stderr().as_raw_handle(), io::stdin().as_raw_handle()] {
        let _ = unsafe { SetHandleInformation(HANDLE(handle), HANDLE_FLAG_INHERIT.0, HANDLE_FLAGS(0)) };
    }
}

fn spawn_server() -> io::Result<()> {
    keep_handles_private();
    Command::new(std::env::current_exe()?)
        .arg("serve")
        .current_dir(std::env::var_os("USERPROFILE").unwrap_or_else(|| r"C:\".into()))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW.0)
        .spawn()?;
    Ok(())
}

/// A new end of the pipe, for one client. `None` if another server already has the pipe.
fn new_end(first: bool) -> Option<File> {
    let first = if first { FILE_FLAG_FIRST_PIPE_INSTANCE } else { FILE_FLAGS_AND_ATTRIBUTES(0) };
    let handle = unsafe {
        CreateNamedPipeW(
            &HSTRING::from(path()),
            PIPE_ACCESS_DUPLEX | first,
            PIPE_TYPE_BYTE | PIPE_REJECT_REMOTE_CLIENTS,
            PIPE_UNLIMITED_INSTANCES,
            65536,
            65536,
            0,
            None,
        )
    };
    (!handle.is_invalid()).then(|| unsafe { File::from_raw_handle(handle.0) })
}

pub fn listen(events: EventLoopProxy<Ev>) {
    let Some(mut end) = new_end(true) else {
        // Another server won the race to start; the client will reach that one.
        std::process::exit(0);
    };
    std::thread::spawn(move || {
        loop {
            // An error here means the client connected first, which is fine.
            let _ = unsafe { ConnectNamedPipe(HANDLE(end.as_raw_handle()), None) };
            // The next end exists before this one closes, so the pipe never disappears.
            let Some(next) = new_end(false) else { std::process::exit(1) };
            let mut client = std::mem::replace(&mut end, next);
            let events = events.clone();
            std::thread::spawn(move || {
                let _ = answer(&mut client, &events);
                let _ = unsafe { DisconnectNamedPipe(HANDLE(client.as_raw_handle())) };
            });
        }
    });
}

fn answer(pipe: &mut File, events: &EventLoopProxy<Ev>) -> io::Result<()> {
    let mut line = String::new();
    BufReader::new((&*pipe).take(1 << 20)).read_line(&mut line)?;
    let request: Value = serde_json::from_str(&line)?;
    let args: Vec<String> = serde_json::from_value(request["args"].clone())?;
    let cwd = request["cwd"].as_str().unwrap_or_default().into();
    if args.is_empty() {
        return Ok(());
    }
    let (reply, answer) = mpsc::channel();
    // A page can keep the browser busy for as long as it likes.
    let patience = Duration::from_secs(if ["cdp", "sm"].contains(&args[0].as_str()) { 8 } else { 20 });
    let _ = events.send_event(Ev::Command { args, cwd, reply });
    let text = answer.recv_timeout(patience).unwrap_or_else(|_| format!("error: {NO_ANSWER}"));
    writeln!(pipe, "{}", json!(text))?;
    pipe.sync_all() // waits until the client has read it
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_whose_process_it_is() {
        assert!(user_of(std::process::id()).unwrap().starts_with("S-1-"));
        // The Windows kernel, which is not ours.
        assert_ne!(user_of(4).ok(), user_of(std::process::id()).ok());
    }
}
