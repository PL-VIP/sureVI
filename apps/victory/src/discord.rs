//! sureVI: a Discord status while the game runs (Rich Presence): what is played and how, the frame rate,
//! the time since the start and a button to the repository.
//!
//! Discord shows a status only for an application registered in its Developer Portal, by that
//! application's id. Give it once: `VICTORY_DISCORD_APP_ID=<id>`, or the id alone in
//! `%LOCALAPPDATA%\victory\discord-app-id.txt`. The application's name is what Discord shows as
//! "Playing ..." (e.g. "sureVI"). Without an id, or without Discord running, nothing is done.
//!
//! The protocol is Discord's local RPC: a named pipe `\\.\pipe\discord-ipc-<0..9>`, frames of an
//! opcode and a length (little endian `u32` each) and JSON; a handshake, then `SET_ACTIVITY`. A
//! thread of ours sends the activity every 15 seconds when it changed (Discord allows five
//! updates in 20 seconds), and finds Discord again if it was closed or started late.

use std::io::{Read, Write};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The repository the status's button leads to.
const REPOSITORY: &str = "https://github.com/PL-VIP/sureVI";
/// The picture beside the status: the project's GitHub picture (Discord takes a URL there).
const PICTURE: &str = "https://github.com/PL-VIP.png";
/// How often the activity is sent again (when it changed).
const EVERY: Duration = Duration::from_secs(15);

const HANDSHAKE: u32 = 0;
const FRAME: u32 = 1;

/// The application id: `VICTORY_DISCORD_APP_ID`, else the file beside the logs; digits only.
fn app_id() -> Option<String> {
    let from_env = std::env::var("VICTORY_DISCORD_APP_ID").ok();
    let from_file = || {
        let home = std::env::var_os("VICTORY_HOME")
            .map(std::path::PathBuf::from)
            .or_else(|| std::env::var_os("LOCALAPPDATA").map(|d| std::path::Path::new(&d).join("victory")))?;
        std::fs::read_to_string(home.join("discord-app-id.txt")).ok()
    };
    let id = from_env.or_else(from_file)?.trim().to_owned();
    (!id.is_empty() && id.len() <= 32 && id.bytes().all(|b| b.is_ascii_digit())).then_some(id)
}

/// Starts the status's thread if an application id is given. `series_s`: the console profile.
pub(crate) fn start(series_s: bool) {
    let Some(id) = app_id() else {
        println!(
            "Discord status: off (no application id; see apps\\victory\\src\\discord.rs or README.md, Discord status)."
        );
        return;
    };
    let started = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let profile = if series_s { "Series S" } else { "Series X" };
    let upscaler = match std::env::var("VICTORY_DLSS_MODE").ok().filter(|_| std::env::var_os("VICTORY_DLSS").is_some()) {
        Some(mode) => format!("DLSS {}", nice_mode(&mode)),
        None => "native".to_owned(),
    };
    let details = format!("GTA VI \u{b7} {profile} \u{b7} {upscaler}");
    let _ = std::thread::Builder::new().name("sureVI discord".into()).spawn(move || run(&id, &details, started));
}

fn nice_mode(mode: &str) -> &str {
    match mode {
        "dlaa" => "DLAA",
        "quality" => "Quality",
        "balanced" => "Balanced",
        "performance" => "Performance",
        "ultraperformance" => "Ultra Performance",
        other => other,
    }
}

/// The thread: connect, then send the activity when it changed; connect again when Discord goes.
fn run(id: &str, details: &str, started: u64) {
    let mut nonce = 0u64;
    loop {
        let Some(mut pipe) = connect(id) else {
            std::thread::sleep(Duration::from_secs(30));
            continue;
        };
        let mut last = String::new();
        loop {
            let state = state();
            if state != last {
                nonce += 1;
                let payload = activity(details, &state, started, nonce);
                if send(&mut pipe, FRAME, &payload).and_then(|()| receive(&mut pipe)).is_err() {
                    break;
                }
                last = state;
            }
            std::thread::sleep(EVERY);
        }
    }
}

/// The second line: the frame rate (with frame generation, both), or the loading before it.
fn state() -> String {
    match victory_hle::current_fps() {
        None => "Loading\u{2026}".to_owned(),
        Some((fps, shown)) if shown > fps + 0.5 => format!("{fps:.0} fps \u{b7} {shown:.0} with frame generation"),
        Some((fps, _)) => format!("{fps:.0} fps"),
    }
}

/// The `SET_ACTIVITY` command.
fn activity(details: &str, state: &str, started: u64, nonce: u64) -> String {
    format!(
        concat!(
            r#"{{"cmd":"SET_ACTIVITY","nonce":"{nonce}","args":{{"pid":{pid},"activity":{{"#,
            r#""details":"{details}","state":"{state}","timestamps":{{"start":{started}}},"#,
            r#""assets":{{"large_image":"{picture}","large_text":"sureVI \u2014 a port, not an emulator"}},"#,
            r#""buttons":[{{"label":"sureVI on GitHub","url":"{repository}"}}]}}}}}}"#
        ),
        nonce = nonce,
        pid = std::process::id(),
        details = escape(details),
        state = escape(state),
        started = started,
        picture = PICTURE,
        repository = REPOSITORY,
    )
}

/// `text` as a JSON string's contents.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// Discord's pipe, after the handshake; `None` if Discord does not run or turns the id down.
fn connect(id: &str) -> Option<std::fs::File> {
    for n in 0..10 {
        let path = format!(r"\\.\pipe\discord-ipc-{n}");
        let Ok(mut pipe) = std::fs::OpenOptions::new().read(true).write(true).open(&path) else {
            continue;
        };
        let hello = format!(r#"{{"v":1,"client_id":"{id}"}}"#);
        if send(&mut pipe, HANDSHAKE, &hello).is_ok() && receive(&mut pipe).is_ok_and(|reply| reply.contains("READY")) {
            return Some(pipe);
        }
    }
    None
}

fn send(pipe: &mut std::fs::File, opcode: u32, json: &str) -> std::io::Result<()> {
    let mut frame = Vec::with_capacity(8 + json.len());
    frame.extend_from_slice(&opcode.to_le_bytes());
    frame.extend_from_slice(&(json.len() as u32).to_le_bytes());
    frame.extend_from_slice(json.as_bytes());
    pipe.write_all(&frame)
}

/// One frame's JSON (the replies are read so that the pipe never fills).
fn receive(pipe: &mut std::fs::File) -> std::io::Result<String> {
    let mut head = [0u8; 8];
    pipe.read_exact(&mut head)?;
    let len = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
    if len > 1 << 20 {
        return Err(std::io::Error::other("a reply too long"));
    }
    let mut body = vec![0u8; len];
    pipe.read_exact(&mut body)?;
    Ok(String::from_utf8_lossy(&body).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_activity_is_json_with_the_repository_button() {
        let a = activity("GTA VI \u{b7} Series S \u{b7} DLSS Performance", "13 fps", 1_700_000_000, 3);
        assert!(a.starts_with(r#"{"cmd":"SET_ACTIVITY","nonce":"3","args":{"pid":"#));
        assert!(a.contains(r#""state":"13 fps""#));
        assert!(a.contains(r#""timestamps":{"start":1700000000}"#));
        assert!(a.contains(r#""buttons":[{"label":"sureVI on GitHub","url":"https://github.com/PL-VIP/sureVI"}]"#));
        assert!(a.ends_with("}}}"));
        assert_eq!(a.matches('{').count(), a.matches('}').count());
    }

    #[test]
    fn text_is_escaped() {
        assert_eq!(escape(r#"a "b" \c"#), r#"a \"b\" \\c"#);
        assert_eq!(escape("x\ny"), "x\\u000ay");
    }

    #[test]
    fn modes_read_well() {
        assert_eq!(nice_mode("ultraperformance"), "Ultra Performance");
        assert_eq!(nice_mode("performance"), "Performance");
    }
}
