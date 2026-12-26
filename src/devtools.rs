//! The browser's own debugging protocol, reached from inside the app so that no debugging
//! port is ever open on the machine.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::mpsc::Sender;

use serde_json::{Value, json};
use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2;
use webview2_com::{
    CallDevToolsProtocolMethodCompletedHandler, DevToolsProtocolEventReceivedEventHandler, take_pwstr,
};
use windows::core::{HSTRING, PWSTR, Result};

const KEEP: usize = 300;

/// What the page logged and requested, oldest first.
#[derive(Default)]
pub struct Log {
    console: VecDeque<Value>,
    network: VecDeque<Value>,
}

impl Log {
    pub fn clear(&mut self) {
        *self = Log::default();
    }

    pub fn to_json(&self) -> Value {
        json!({ "console": self.console, "network": self.network })
    }

    /// Whether something the page's scripts asked for is still on its way.
    pub fn is_fetching(&self) -> bool {
        // "ms" is only there once a request has ended, well or badly.
        self.network.iter().any(|r| r["ms"].is_null() && (r["type"] == "Fetch" || r["type"] == "XHR"))
    }

    fn request(&mut self, id: &Value) -> Option<&mut Value> {
        self.network.iter_mut().rev().find(|r| r["id"] == *id)
    }

    fn record(&mut self, event: &str, e: &Value) {
        let id = &e["requestId"];
        match event {
            "Runtime.consoleAPICalled" => {
                let args = e["args"].as_array().map(Vec::as_slice).unwrap_or_default();
                let text: Vec<_> = args.iter().map(argument).collect();
                let at = &e["stackTrace"]["callFrames"][0];
                self.say(&e["type"], text.join(" "), &at["url"], &at["lineNumber"]);
            }
            "Runtime.exceptionThrown" => {
                let d = &e["exceptionDetails"];
                let text = d["exception"]["description"].as_str().or(d["text"].as_str()).unwrap_or_default();
                self.say(&json!("error"), text.into(), &d["url"], &d["lineNumber"]);
            }
            "Log.entryAdded" => {
                let d = &e["entry"];
                self.say(&d["level"], d["text"].as_str().unwrap_or_default().into(), &d["url"], &d["lineNumber"]);
            }
            "Network.requestWillBeSent" => {
                // A redirect reuses the id: close the first hop before adding the next.
                if e["redirectResponse"].is_object() {
                    let status = e["redirectResponse"]["status"].clone();
                    if let Some(r) = self.request(id) {
                        r["status"] = status;
                    }
                }
                let q = &e["request"];
                push(&mut self.network, json!({
                    "id": id, "method": q["method"], "url": q["url"], "type": e["type"],
                    "sent": q["headers"], "body": q["postData"], "start": e["timestamp"],
                }));
            }
            "Network.responseReceived" => {
                if let Some(r) = self.request(id) {
                    r["status"] = e["response"]["status"].clone();
                    r["mime"] = e["response"]["mimeType"].clone();
                    r["received"] = e["response"]["headers"].clone();
                }
            }
            "Network.loadingFinished" | "Network.loadingFailed" => {
                if let Some(r) = self.request(id) {
                    let took = e["timestamp"].as_f64().unwrap_or(0.0) - r["start"].as_f64().unwrap_or(0.0);
                    r["ms"] = json!((took * 1000.0).round());
                    r["bytes"] = e["encodedDataLength"].clone();
                    r["error"] = e["errorText"].clone();
                }
            }
            _ => {}
        }
    }

    fn say(&mut self, level: &Value, text: String, url: &Value, line: &Value) {
        let line = line.as_u64().map(|n| n + 1);
        push(&mut self.console, json!({ "level": level, "text": text, "url": url, "line": line }));
    }
}

fn push(list: &mut VecDeque<Value>, entry: Value) {
    if list.len() == KEEP {
        list.pop_front();
    }
    list.push_back(entry);
}

fn argument(arg: &Value) -> String {
    match (&arg["value"], arg["description"].as_str()) {
        (Value::String(s), _) => s.clone(),
        (Value::Null, Some(description)) => description.into(),
        (value, _) => value.to_string(),
    }
}

/// Starts recording. The console events only arrive once someone asks for the console
/// (`Runtime.enable`), and the browser then replays what the page logged before that.
pub fn record(webview: &ICoreWebView2, log: &Rc<RefCell<Log>>) -> Result<()> {
    for event in [
        "Runtime.consoleAPICalled",
        "Runtime.exceptionThrown",
        "Log.entryAdded",
        "Network.requestWillBeSent",
        "Network.responseReceived",
        "Network.loadingFinished",
        "Network.loadingFailed",
    ] {
        let log = log.clone();
        listen(webview, event, move |_, e| log.borrow_mut().record(event, &e))?;
    }
    call(webview, "Network.enable", "{}", None)
}

type Pressed = Rc<dyn Fn(String, u64)>;

/// Puts the hover bar in every page, in a world of its own that the page cannot reach, and
/// passes on the buttons the user presses, with the id of the world they were pressed in.
pub fn add_bar(webview: &ICoreWebView2, pressed: impl Fn(String, u64) + 'static) -> Result<()> {
    let pressed: Pressed = Rc::new(pressed);
    listen(webview, "Page.frameNavigated", move |webview, e| {
        if e["frame"]["parentId"].is_string() {
            return;
        }
        let params = json!({ "frameId": e["frame"]["id"], "worldName": "conjure bar" });
        let (page, pressed) = (webview.clone(), pressed.clone());
        let _ = call_then(webview, "Page.createIsolatedWorld", &params.to_string(), move |answer| {
            if let Some(world) = parse(answer)["executionContextId"].as_u64() {
                let script = json!({ "contextId": world, "expression": include_str!("bar.js") });
                let _ = call(&page, "Runtime.evaluate", &script.to_string(), None);
                wait_for_press(&page, world, pressed);
            }
        });
    })?;
    call(webview, "Page.enable", "{}", None)
}

/// Asks the bar for the next press, again and again until its page is gone. (A binding
/// would need `Runtime.enable`, which makes the browser hold on to all a page logs.)
fn wait_for_press(webview: &ICoreWebView2, world: u64, pressed: Pressed) {
    let ask = json!({ "contextId": world, "expression": "nextPress()", "awaitPromise": true });
    let page = webview.clone();
    let _ = call_then(webview, "Runtime.evaluate", &ask.to_string(), move |answer| {
        if let Some(action) = parse(answer)["result"]["value"].as_str() {
            pressed(action.into(), world);
            wait_for_press(&page, world, pressed);
        }
    });
}

fn parse(answer: Result<String>) -> Value {
    answer.ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
}

fn listen(webview: &ICoreWebView2, event: &str, heard: impl Fn(&ICoreWebView2, Value) + 'static) -> Result<()> {
    let handler = DevToolsProtocolEventReceivedEventHandler::create(Box::new(move |webview, args| {
        let (Some(webview), Some(args)) = (webview, args) else { return Ok(()) };
        let mut text = PWSTR::null();
        unsafe { args.ParameterObjectAsJson(&mut text)? };
        if let Ok(e) = serde_json::from_str(&take_pwstr(text)) {
            heard(&webview, e);
        }
        Ok(())
    }));
    unsafe {
        webview
            .GetDevToolsProtocolEventReceiver(&HSTRING::from(event))?
            .add_DevToolsProtocolEventReceived(&handler, &mut 0)
    }
}

/// Calls `sm` from page.js, in its own world beside the page. The answer is the one to
/// `Runtime.evaluate`.
pub fn call_sm(webview: &ICoreWebView2, what: &str, reply: Sender<String>) -> Result<()> {
    // hasOwn, because an element with the id "sm" also shows up as `globalThis.sm`.
    let script = format!(
        "Object.hasOwn(globalThis, 'sm') || (globalThis.sm = {});\nsm.{what}", include_str!("page.js"),
    );
    let page = webview.clone();
    call_then(webview, "Page.getFrameTree", "{}", move |answer| {
        let world = json!({ "frameId": parse(answer)["frameTree"]["frame"]["id"], "worldName": "conjure" });
        let same_page = page.clone();
        let _ = call_then(&page, "Page.createIsolatedWorld", &world.to_string(), move |answer| {
            // Without a world the script would run in the page itself, which must never happen.
            let Some(world) = parse(answer)["executionContextId"].as_u64() else {
                let _ = reply.send("error: the page is being replaced".into());
                return;
            };
            let params = json!({ "expression": script, "contextId": world, "returnByValue": true });
            let _ = call(&same_page, "Runtime.evaluate", &params.to_string(), Some(reply));
        });
    })
}

/// The answer goes to `reply` when the browser has it, not before this returns.
pub fn call(webview: &ICoreWebView2, method: &str, params: &str, reply: Option<Sender<String>>) -> Result<()> {
    call_then(webview, method, params, move |answer| {
        if let Some(reply) = reply {
            let _ = reply.send(answer.unwrap_or_else(|e| format!("error: {}", e.message())));
        }
    })
}

fn call_then(
    webview: &ICoreWebView2, method: &str, params: &str, then: impl FnOnce(Result<String>) + 'static,
) -> Result<()> {
    let handler = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |status, result| {
        then(match status {
            Ok(()) => Ok(result),
            Err(e) if result.is_empty() => Err(e),
            Err(e) => Err(windows::core::Error::new(e.code(), result)),
        });
        Ok(())
    }));
    unsafe {
        webview.CallDevToolsProtocolMethod(&HSTRING::from(method), &HSTRING::from(params), &handler)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_redirect_keeps_both_hops() {
        let mut log = Log::default();
        let send = |url: &str| json!({ "requestId": "1", "timestamp": 1.0, "type": "Document", "request": { "method": "GET", "url": url } });
        log.record("Network.requestWillBeSent", &send("http://a/"));
        let mut hop = send("https://a/");
        hop["redirectResponse"] = json!({ "status": 301 });
        log.record("Network.requestWillBeSent", &hop);
        log.record("Network.responseReceived", &json!({ "requestId": "1", "response": { "status": 200 } }));
        log.record("Network.loadingFinished", &json!({ "requestId": "1", "timestamp": 1.25, "encodedDataLength": 9 }));
        let all = log.to_json();
        assert_eq!((&all["network"][0]["status"], &all["network"][1]["status"]), (&json!(301), &json!(200)));
        assert_eq!(all["network"][1]["ms"], 250.0);
    }

    #[test]
    fn knows_when_a_script_is_waiting_for_an_answer() {
        let mut log = Log::default();
        let send = |id: &str, kind: &str| json!({ "requestId": id, "timestamp": 1.0, "type": kind, "request": {} });
        log.record("Network.requestWillBeSent", &send("1", "Image"));
        assert!(!log.is_fetching());
        log.record("Network.requestWillBeSent", &send("2", "Fetch"));
        assert!(log.is_fetching());
        log.record("Network.loadingFailed", &json!({ "requestId": "2", "timestamp": 2.0, "errorText": "x" }));
        assert!(!log.is_fetching());
    }

    #[test]
    fn the_log_does_not_grow_forever() {
        let mut log = Log::default();
        for n in 0..KEEP + 5 {
            log.record("Runtime.consoleAPICalled", &json!({ "type": "log", "args": [{ "value": n }] }));
        }
        assert_eq!(log.console.len(), KEEP);
        assert_eq!(log.console[0]["text"], "5");
    }
}
