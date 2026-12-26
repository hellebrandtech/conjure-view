# Conjure

A browser for your AI that you can watch.

Ask for something and it appears on your screen: a web page, PDF, picture, video or text file, in a
borderless window of any shape, on any of your monitors. The AI can also read the page, click, type
and debug it while you look on. An orange ring shows where it clicks.

It is one Windows program written in Rust, using the WebView2 browser that comes with Windows 11. It
works with Claude Code, Claude Desktop, Codex and the ChatGPT desktop app.

## Build

Needs Windows and [Rust](https://rustup.rs).

    powershell -ExecutionPolicy Bypass -File build.ps1

This puts `conjure.exe` in `plugin/server` and in `~/.cargo/bin`.

## Try it

    conjure show https://example.com
    conjure show C:\path\to\report.pdf --monitor 2 --size 900x1200 --at top-right
    conjure show https://example.com --id round --shape circle --size 400x400
    conjure list
    conjure quit

Move the mouse to the top of a window for its buttons: drag, camera, mute, close. The camera copies
the whole window as a picture and saves it in Pictures\conjure.

## Install

- `plugin/` is a plugin for both Claude Code (`.claude-plugin`, `.mcp.json`) and Codex and ChatGPT
  desktop (`plugin.json`, `mcp.json`). Build first: the program itself is not in git.
- `mcpb/` is the Claude Desktop extension. Copy `conjure.exe` into `mcpb/server`, then run
  `npx @anthropic-ai/mcpb pack mcpb conjure.mcpb`.

## Safety

- The `type` tool refuses password, card and one-time-code fields, except on localhost.
- Cookies and sign-in headers are hidden from it in the network view.
- Windows are hidden from screenshots and screen sharing unless you ask otherwise.
- No debugging port is opened, so other web pages cannot reach it.
- Any program running as you can use it, and with it the sites you are signed in to in its windows.
- Logins are kept in `.conjure` in your user folder.

## Tests

    cargo test
    node tests/pages.mjs plugin\server\conjure.exe tests
    node tests/windows.mjs plugin\server\conjure.exe tests

The two scripts open real windows, and expect at least four screens.
