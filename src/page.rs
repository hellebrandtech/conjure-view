//! Reading, working and debugging the page in a window.

use std::fmt::Write;
use std::thread::sleep;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use url::form_urlencoded;

use crate::pipe;

type Res<T> = Result<T, String>;

const MAX: usize = 8000;

/// How long a page has to stay the same before it counts as finished.
const QUIET: Duration = Duration::from_millis(50);
/// How long to wait for data a click may have asked for.
const DATA: Duration = Duration::from_millis(150);
const RETRY: Duration = Duration::from_millis(10);

pub struct Page {
    pub id: String,
}

impl Page {
    fn ask(&self, command: &[&str]) -> Res<String> {
        let command: Vec<String> = command.iter().map(|s| s.to_string()).collect();
        let reply = pipe::request_from_session(&command).map_err(|e| e.to_string())?;
        match reply.strip_prefix("error: ") {
            Some(e) => {
                // The browser reports its own errors as {"code":..,"message":..}.
                let inner = serde_json::from_str::<Value>(e).ok();
                Err(inner.and_then(|v| v["message"].as_str().map(String::from)).unwrap_or(e.into()))
            }
            None => Ok(reply),
        }
    }

    fn cdp(&self, method: &str, params: Value) -> Res<Value> {
        let reply = self.ask(&["cdp", &self.id, method, &params.to_string()])?;
        serde_json::from_str(&reply).map_err(|e| e.to_string())
    }

    /// Calls `sm` from page.js.
    fn sm(&self, call: &str) -> Res<Value> {
        let answer = self.ask(&["sm", &self.id, call])?;
        value_of(&serde_json::from_str(&answer).map_err(|e| e.to_string())?)
    }

    /// Waits until the page has loaded and been quiet for a moment, or has had long enough.
    /// `acted` is for right after a click or a key, when the page may not have reacted yet.
    fn settle(&self, acted: bool) -> Res<()> {
        let start = Instant::now();
        let mut again = acted;
        while start.elapsed() < Duration::from_secs(10) {
            let loading = self.ask(&["loading", "--id", &self.id])?;
            // Data only counts for a moment: some pages keep a request open for minutes.
            if loading == "true" || (loading == "data" && acted && start.elapsed() < DATA) {
                again = true;
                sleep(RETRY);
                continue;
            }
            match self.sm(&format!("quiet({again})")) {
                Ok(ms) => {
                    again = false;
                    let quiet = Duration::from_secs_f64(ms.as_f64().unwrap_or(0.0) / 1000.0);
                    if quiet >= QUIET {
                        break;
                    }
                    sleep(QUIET - quiet);
                }
                Err(e) if e == pipe::NO_ANSWER => return Err(e),
                // A page in the middle of being replaced.
                Err(_) => sleep(RETRY),
            }
        }
        Ok(())
    }

    pub fn read(&self, find: Option<&str>, max: usize) -> Res<String> {
        self.settle(false)?;
        self.text(find, max)
    }

    fn text(&self, find: Option<&str>, max: usize) -> Res<String> {
        let page = self.sm("read()")?;
        let text = page["text"].as_str().unwrap_or_default();
        let shown = match find {
            Some(find) => matching(text, find),
            None => cut(text, 0, max),
        };
        Ok(format!("{}\n{}\n\n{shown}", page["title"].as_str().unwrap_or_default(), hide_in_url(&plain(&page["url"]))))
    }

    /// The window's content as a base64 JPEG.
    pub fn picture(&self) -> Res<String> {
        self.settle(false)?;
        let shot = self.cdp("Page.captureScreenshot", json!({ "format": "jpeg", "quality": 75 }))?;
        Ok(shot["data"].as_str().unwrap_or_default().into())
    }

    pub fn click(&self, at: u64) -> Res<String> {
        self.pretend_focus()?;
        let spot = self.sm(&format!("locate({at})"))?;
        for kind in ["mousePressed", "mouseReleased"] {
            self.cdp("Input.dispatchMouseEvent", json!({
                "type": kind, "x": spot["x"], "y": spot["y"], "button": "left", "clickCount": 1,
            }))?;
        }
        let _ = self.sm("done()"); // fails if the click already led to a new page
        self.after()
    }

    pub fn type_text(&self, at: Option<u64>, text: &str, keep: bool, enter: bool) -> Res<String> {
        self.pretend_focus()?;
        let call = format!("focus({}, {}, {keep})", at.unwrap_or(0), json!(text));
        if self.sm(&call)? == true {
            if text.is_empty() && !keep {
                self.key("Delete", 46, "")?;
            } else {
                self.cdp("Input.insertText", json!({ "text": text }))?;
            }
        }
        if enter {
            self.key("Enter", 13, "\r")?;
        }
        self.after()
    }

    fn key(&self, key: &str, code: u32, text: &str) -> Res<()> {
        for kind in ["keyDown", "keyUp"] {
            let text = if kind == "keyDown" { text } else { "" };
            self.cdp("Input.dispatchKeyEvent", json!({
                "type": kind, "key": key, "code": key, "windowsVirtualKeyCode": code, "text": text,
            }))?;
        }
        Ok(())
    }

    /// The window never takes the user's keyboard, so the page has to be told it is in front.
    fn pretend_focus(&self) -> Res<()> {
        self.cdp("Emulation.setFocusEmulationEnabled", json!({ "enabled": true })).map(drop)
    }

    /// What the page looks like once an action has had its effect.
    fn after(&self) -> Res<String> {
        self.settle(true)?;
        self.text(None, MAX)
    }

    pub fn run_js(&self, code: &str) -> Res<String> {
        self.settle(false)?;
        let answer = self.cdp("Runtime.evaluate", json!({
            "expression": code, "returnByValue": true, "awaitPromise": true, "replMode": true, "timeout": 5000,
        }))?;
        let value = value_of(&answer)?;
        let text = match value {
            Value::Null => answer["result"]["description"].as_str().unwrap_or("undefined or null").into(),
            Value::String(s) => s,
            other => serde_json::to_string_pretty(&other).unwrap(),
        };
        Ok(cut(&text, 0, MAX))
    }

    pub fn console(&self, find: Option<&str>) -> Res<String> {
        self.settle(false)?;
        // The first time, the browser answers this by replaying what the page already logged.
        self.cdp("Log.enable", json!({}))?;
        self.cdp("Runtime.enable", json!({}))?;
        sleep(Duration::from_millis(100));
        let log = self.log()?;
        let mut out = String::new();
        for m in log["console"].as_array().into_iter().flatten() {
            let _ = write!(out, "{}: {}", plain(&m["level"]), plain(&m["text"]));
            if m["url"].as_str().is_some_and(|u| !u.is_empty()) {
                let _ = write!(out, "  ({}:{})", hide_in_url(&plain(&m["url"])), m["line"]);
            }
            out.push('\n');
        }
        Ok(listing(&out, find, "The console is empty."))
    }

    pub fn network(&self, find: Option<&str>) -> Res<String> {
        self.settle(false)?;
        let log = self.log()?;
        let mut out = String::new();
        for r in log["network"].as_array().into_iter().flatten() {
            let status = match (&r["error"], &r["status"]) {
                (Value::String(e), _) => e.clone(),
                (_, Value::Null) => "pending".into(),
                (_, s) => s.to_string(),
            };
            let kb = r["bytes"].as_f64().unwrap_or(0.0) / 1024.0;
            let _ = writeln!(
                out, "{} {status} {} {} {kb:.1}KB {}ms id={}",
                plain(&r["method"]), plain(&r["type"]), clip(&hide_in_url(&plain(&r["url"])), 200), r["ms"].as_f64().unwrap_or(0.0), plain(&r["id"]),
            );
        }
        Ok(listing(&out, find, "No requests recorded."))
    }

    pub fn request(&self, id: &str, find: Option<&str>, from: usize) -> Res<String> {
        let log = self.log()?;
        let all = log["network"].as_array().map(Vec::as_slice).unwrap_or_default();
        let r = all.iter().rev().find(|r| r["id"] == id).ok_or("no request with that id; list the network again")?;
        let mut out = format!("{} {}\nstatus {}  {}\n", plain(&r["method"]), hide_in_url(&plain(&r["url"])), r["status"], plain(&r["mime"]));
        for (title, key) in [("sent headers", "sent"), ("received headers", "received")] {
            let _ = writeln!(out, "\n{title}:");
            for (name, value) in r[key].as_object().into_iter().flatten() {
                let value = if is_secret_header(name) { "(hidden)".into() } else { clip(&hide_in_url(&plain(value)), 300) };
                let _ = writeln!(out, "  {name}: {value}");
            }
        }
        if let Some(sent) = r["body"].as_str() {
            let _ = writeln!(out, "\nsent body:\n{}", clip(&hide_sent(sent), 2000));
        }
        let body = match self.cdp("Network.getResponseBody", json!({ "requestId": id })) {
            Ok(b) if b["base64Encoded"] == true => "(binary)".into(),
            Ok(b) => {
                let text = b["body"].as_str().unwrap_or_default();
                excerpt(&hide_received(text, &plain(&r["mime"])), find, from)
            }
            Err(e) => format!("(not available: {e})"),
        };
        Ok(format!("{out}\nresponse body:\n{body}"))
    }

    /// Without a `url`: the page's HTML as the server sent it, and the files it uses.
    pub fn source(&self, url: Option<&str>, find: Option<&str>, from: usize) -> Res<String> {
        self.settle(false)?;
        self.cdp("Page.enable", json!({}))?;
        let tree = self.cdp("Page.getResourceTree", json!({}))?;
        let mut files = Vec::new();
        collect(&tree["frameTree"], &mut files);
        let page = plain(&tree["frameTree"]["frame"]["url"]);
        let want = url.unwrap_or(&page);
        let (frame, want, _) = files
            .iter()
            .find(|(_, u, _)| u == want || hide_in_url(u) == want)
            .or_else(|| files.iter().find(|(_, u, _)| u.contains(want)))
            .ok_or("no such file on this page")?;
        let file = self.cdp("Page.getResourceContent", json!({ "frameId": frame, "url": want }))?;
        let text = if file["base64Encoded"] == true { "(binary)" } else { file["content"].as_str().unwrap_or_default() };
        let mut out = format!("{}\n\n{}", hide_in_url(want), excerpt(text, find, from));
        if url.is_none() && find.is_none() && from == 0 {
            out.push_str("\n\nFiles (pass one as url to see it):\n");
            for (_, u, kind) in files.iter().filter(|(_, _, k)| ["Document", "Script", "Stylesheet"].contains(&k.as_str())).take(80) {
                let _ = writeln!(out, "{kind} {}", clip(&hide_in_url(u), 200));
            }
        }
        Ok(out)
    }

    pub fn element(&self, at: u64) -> Res<String> {
        Ok(cut(&plain(&self.sm(&format!("element({at})"))?), 0, MAX))
    }

    pub fn devtools(&self) -> Res<String> {
        self.ask(&["devtools", "--id", &self.id])
    }

    fn log(&self) -> Res<Value> {
        serde_json::from_str(&self.ask(&["log", "--id", &self.id])?).map_err(|e| e.to_string())
    }
}

fn value_of(answer: &Value) -> Res<Value> {
    let failure = &answer["exceptionDetails"];
    if failure.is_object() {
        let text = failure["exception"]["description"].as_str().or(failure["text"].as_str()).unwrap_or("script failed");
        let first = text.lines().next().unwrap_or(text);
        return Err(first.strip_prefix("Error: ").unwrap_or(first).into());
    }
    Ok(answer["result"]["value"].clone())
}

fn collect(tree: &Value, files: &mut Vec<(String, String, String)>) {
    let frame = &tree["frame"];
    files.push((plain(&frame["id"]), plain(&frame["url"]), "Document".into()));
    for r in tree["resources"].as_array().into_iter().flatten() {
        files.push((plain(&frame["id"]), plain(&r["url"]), plain(&r["type"])));
    }
    for child in tree["childFrames"].as_array().into_iter().flatten() {
        collect(child, files);
    }
}

fn is_secret_header(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    ["cookie", "authorization", "token", "api-key", "apikey", "secret", "csrf"].iter().any(|s| name.contains(s))
}

/// The names forms and APIs give to what nobody but the user should see.
fn is_secret_field(name: &str) -> bool {
    let mut words = String::new();
    let mut before = ' ';
    for c in name.chars() {
        // userPin -> user pin
        if !c.is_alphanumeric() || (before.is_lowercase() && c.is_uppercase()) {
            words.push(' ');
        }
        if c.is_alphanumeric() {
            words.extend(c.to_lowercase());
        }
        before = c;
    }
    let joined = words.replace(' ', "");
    joined == "code"
        || words.split(' ').any(|w| ["pass", "pin"].contains(&w))
        || [
            "passw", "passcode", "passphrase", "pwd", "token", "secret", "otp", "onetime", "cvc", "cvv", "card",
            "ssn", "apikey", "credential", "authcode", "securitycode", "verificationcode", "verifycode", "smscode",
        ]
        .iter()
        .any(|s| joined.contains(s))
}

/// Sign-in pages hand over tokens after the # as well, and some apps keep a whole address there.
fn hide_in_url(url: &str) -> String {
    let marks = ['?', '#', '&'];
    let mut out = String::new();
    let mut hiding = false;
    for part in url.split_inclusive(marks) {
        let pair = part.trim_end_matches(marks);
        let was_hiding = hiding;
        let name = pair.split_once('=').map(|(name, _)| name);
        // A secret ends at the next & or #; anything else still belongs to it.
        let next = out.is_empty() || out.ends_with(['&', '#']);
        if let Some(name) = name && (next || !hiding) {
            hiding = form_urlencoded::parse(name.as_bytes()).any(|(name, _)| is_secret_field(&name));
        }
        match name {
            Some(name) if hiding && (next || !was_hiding) => out.extend([name, "=(hidden)"]),
            _ if hiding && was_hiding && !next => {}
            _ => out.push_str(pair),
        }
        out.push_str(&part[pair.len()..]);
    }
    out
}

/// What a server answered. Pages and scripts are left alone: they are what one debugs.
fn hide_received(text: &str, mime: &str) -> String {
    let page = ["html", "javascript", "css"].iter().any(|page| mime.contains(page));
    if page { hide_in_json(text).unwrap_or(text.into()) } else { hide_sent(text) }
}

/// `None` when this is not JSON. The text stays as it was when there is nothing to hide.
fn hide_in_json(text: &str) -> Option<String> {
    fn hide(v: &mut Value) -> bool {
        match v {
            Value::Array(list) => list.iter_mut().fold(false, |any, v| hide(v) | any),
            Value::Object(fields) => fields.iter_mut().fold(false, |any, (name, v)| {
                // {"code": 404} is an error number, not a sign-in code.
                let harmless = v.is_null() || v.is_boolean() || (v.is_number() && name == "code");
                if is_secret_field(name) && !harmless {
                    *v = json!("(hidden)");
                    return true;
                }
                hide(v) | any
            }),
            _ => false,
        }
    }
    let mut v: Value = serde_json::from_str(text).ok()?;
    Some(if hide(&mut v) { v.to_string() } else { text.into() })
}

/// When it is neither JSON nor a form, one mention of a secret hides all of it.
fn hide_sent(body: &str) -> String {
    if let Some(json) = hide_in_json(body) {
        return json;
    }
    let mentions = |text: &str| text.split(|c: char| !c.is_alphanumeric() && c != '_' && c != '-').any(is_secret_field);
    // In the value too: some sites send a whole JSON login as one field.
    let has_secret = |form: &str| {
        form_urlencoded::parse(form.as_bytes()).any(|(name, value)| is_secret_field(&name) || mentions(&name) || mentions(&value))
    };
    let is_form = body.contains('=') && body.chars().all(|c| c.is_alphanumeric() || "%+-_.~[]*!'()&=".contains(c));
    if is_form {
        // An encoded name can be a whole JSON login, so only an ordinary one is shown.
        let ordinary = |name: &str| {
            form_urlencoded::parse(name.as_bytes()).all(|(n, _)| n.chars().all(|c| c.is_alphanumeric() || "-_.[]".contains(c)))
        };
        let hide = |pair: &str| match pair.split_once('=') {
            _ if !has_secret(pair) => pair.to_string(),
            Some((name, _)) if ordinary(name) => format!("{name}=(hidden)"),
            _ => "(hidden)".into(),
        };
        return body.split('&').map(hide).collect::<Vec<_>>().join("&");
    }
    if mentions(body) || has_secret(body) {
        return "(hidden: it may hold a password or a sign-in token)".into();
    }
    body.into()
}

fn plain(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn clip(s: &str, max: usize) -> String {
    let end = s.floor_char_boundary(max);
    if end < s.len() { format!("{}\u{2026}", &s[..end]) } else { s.into() }
}

/// `max` bytes of `text` starting at `from`, saying how much there is in all.
fn cut(text: &str, from: usize, max: usize) -> String {
    let start = text.floor_char_boundary(from);
    let end = text.floor_char_boundary(start.saturating_add(max));
    match (start, end) {
        (0, end) if end == text.len() => text.into(),
        _ => format!("{}\n\n(showing {start}-{end} of {})", &text[start..end], text.len()),
    }
}

/// The lines that contain `find`, whatever the case.
fn matching(text: &str, find: &str) -> String {
    let find = find.to_lowercase();
    let hits: Vec<_> = text.lines().filter(|l| l.to_lowercase().contains(&find)).take(60).collect();
    if hits.is_empty() { format!("Nothing contains \"{find}\".") } else { cut(&hits.join("\n"), 0, MAX) }
}

fn listing(text: &str, find: Option<&str>, empty: &str) -> String {
    match find {
        _ if text.is_empty() => empty.into(),
        Some(find) => matching(text, find),
        // The newest entries are at the end, and matter most.
        None => {
            let start = text.ceil_char_boundary(text.len().saturating_sub(MAX));
            let older = if start > 0 { "(older entries left out; use find)\n" } else { "" };
            format!("{older}{}", &text[start..])
        }
    }
}

/// Source code: part of it, or the surroundings of each match. Files are often one
/// enormous line, so matches are cut by characters and not by lines.
fn excerpt(text: &str, find: Option<&str>, from: usize) -> String {
    let Some(find) = find.filter(|f| !f.is_empty()) else { return cut(text, from, MAX) };
    // Changing only ASCII keeps every position the same as in `text`.
    let (haystack, needle) = (text.to_ascii_lowercase(), find.to_ascii_lowercase());
    let mut out = String::new();
    let (mut at, mut count) = (from.min(text.len()), 0);
    at = text.ceil_char_boundary(at);
    while let Some(i) = haystack[at..].find(&needle).map(|i| i + at) {
        count += 1;
        let start = text.floor_char_boundary(i.saturating_sub(200));
        let end = text.ceil_char_boundary((i + needle.len() + 200).min(text.len()));
        let line = text[..i].matches('\n').count() + 1;
        let _ = writeln!(out, "--- line {line}, position {i}\n{}", &text[start..end]);
        at = end;
        if count == 15 {
            let _ = writeln!(out, "(more may follow; pass from={end})");
            break;
        }
    }
    if count == 0 { format!("Nothing contains \"{find}\".") } else { out }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cutting_never_splits_a_character() {
        let text = "é".repeat(100);
        assert!(cut(&text, 1, 11).starts_with("ééééé"));
        assert_eq!(cut("short", 0, 100), "short");
        assert!(cut("short", 99, 10).contains("5-5 of 5"));
        assert!(excerpt(&format!("{text}FIND{text}"), Some("find"), 3).contains("éFINDé"));
        assert!(excerpt("abc", Some("zzz"), 0).starts_with("Nothing"));
    }

    #[test]
    fn sign_in_headers_are_hidden() {
        for name in ["Cookie", "set-cookie", "Authorization", "X-CSRF-Token", "x-api-key"] {
            assert!(is_secret_header(name), "{name}");
        }
        assert!(!is_secret_header("content-type"));
    }

    #[test]
    fn typed_secrets_are_hidden_in_requests() {
        assert_eq!(hide_sent("user=paul&user%5Bpassword%5D=hunter2&pin=12"), "user=paul&user%5Bpassword%5D=(hidden)&pin=(hidden)");
        let json = hide_sent(r#"{"user":"paul","login":{"Password":"hunter2","card":{"number":4111}},"list":[{"otp":123456}]}"#);
        assert!(json.contains("paul") && !json.contains("hunter2") && !json.contains("4111") && !json.contains("123456"), "{json}");
        assert!(!hide_sent("--x\r\nname=\"password\"\r\n\r\nhunter2").contains("hunter2"));
        assert_eq!(hide_sent(r#"{ "want": 2, "code": 404 }"#), r#"{ "want": 2, "code": 404 }"#);
        assert_eq!(hide_in_url("https://a/cb?state=1&code=abc"), "https://a/cb?state=1&code=(hidden)");
        assert_eq!(hide_in_url("https://a/cb#access_token=abc&x=1"), "https://a/cb#access_token=(hidden)&x=1");
        assert_eq!(hide_in_url("https://a/?state=1#access_token=abc"), "https://a/?state=1#access_token=(hidden)");
        assert_eq!(hide_in_url("https://a/#/in?token=abc"), "https://a/#/in?token=(hidden)");
        assert_eq!(hide_in_url("https://a/b#part"), "https://a/b#part");
        for url in ["https://a/#access_token=abc&state=/x?y=1", "https://a/#/in?token=abc&next=/x?y=1", "https://a/?token=q?abc", "https://a/?token=q?x=abc", "https://a/?token=q?x=1?abc&b=2"] {
            assert!(!hide_in_url(url).contains("abc"), "{url}");
        }
        for body in ["password=x?abc&a=1", "user=paul\r\npassword=abc", "a=1;token=abc", "a=1&b=\"token\":\"abc\"", "user%5Bpass%5D=abc!", "user%5Bpin%5D=abc&note=hi,",
            "data=%7B%22password%22%3A%22abc!%22%7D", "a=(password=abc)", "api%5Bkey%5D=abc&note=hi,", "api.key=abc&note=hi,", "api.key=abc",
            "%7B%22password%22%3A%22abc%22%7D=", "a=1&%7B%22password%22%3A%22abc%22%7D"] {
            assert!(!hide_sent(body).contains("abc"), "{body}");
        }
        for text in ["for(;;);{\"token\":\n\"abc\"}", "{\"a\":1}\n{\"token\":\"abc\"}", "data: {\"token\":\"abc\"}\n\ndata: [DONE]", "{\"token\":\"abc\", oops", "token=abc;{\"a\":1}", "{\"a\":1,\"url\":\"x=1&y=2\",\"otp\":\"abc\",}", "auth_code: abc"] {
            assert!(!hide_received(text, "text/plain").contains("abc"), "{text}");
        }
        assert_eq!(hide_received("all good", "text/plain"), "all good");
        for name in ["userPin", "user[pass]", "one-time", "cardNumber", "OTPCode", "auth_code", "Password"] {
            assert!(is_secret_field(name), "{name}");
        }
        for name in ["shipping", "countryCode", "passenger", "name", "spinner"] {
            assert!(!is_secret_field(name), "{name}");
        }
        assert_eq!(hide_sent("%70assword=x&a=1"), "%70assword=(hidden)&a=1");
        assert!(!hide_received(")]}'\n{\"id_token\":\"abc\"}", "application/json").contains("abc"));
        assert_eq!(hide_received("access_token=abc&x=1", "application/x-www-form-urlencoded"), "access_token=(hidden)&x=1");
        assert_eq!(hide_received("<html>password", "text/html"), "<html>password");
    }
}
