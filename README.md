# Conjure View

A browser for your AI that you can watch. The command is `conjure`, so just say "conjure that up".

[![Conjure View changing its windows into a cat, a fish, a ghost, a star, a cloud and a cactus](docs/demo.webp)](docs/demo.mp4)

[Watch the demo](docs/demo.mp4), 31 seconds with sound.

Ask for something and it appears on your screen: a web page, PDF, picture, video or text file, in a
borderless window of any shape, on any of your monitors. The AI can also read the page, click, type
and debug it while you look on. An orange ring shows where it clicks.

It is one Windows program written in Rust, using the WebView2 browser that comes with Windows 11. It
works with Claude Code, Claude Desktop, Codex and the ChatGPT desktop app.

## Install

Needs Windows 11, or Windows 10 with the
[WebView2 runtime](https://developer.microsoft.com/microsoft-edge/webview2). Get the files from the
[latest release](https://github.com/hellebrandtech/conjure-view/releases/latest). The program is not
signed yet, so Windows may warn you about it.

- **Claude Desktop:** `conjure.mcpb`, in Settings > Extensions > Advanced settings > Install Extension.
- **Claude Code:** unzip `conjure-plugin.zip` somewhere it can stay, then

      claude plugin marketplace add C:\path\to\conjure
      claude plugin install conjure@conjure

- **Codex and ChatGPT desktop:** the same folder, then

      codex plugin marketplace add C:\path\to\conjure
      codex plugin add conjure@conjure

Then ask for something: "Conjure up this PDF on my other screen."

## Try it

    conjure show https://example.com
    conjure show C:\path\to\report.pdf --monitor 2 --size 900x1200 --at top-right
    conjure show https://example.com --id round --shape circle --size 400x400
    conjure list
    conjure quit

Move the mouse to the top of a window for its buttons: drag, camera, mute, close. The camera copies
the whole window as a picture and saves it in Pictures\conjure.

## Safety

- The `type` tool refuses password, card and one-time-code fields, except on localhost.
- Cookies, passwords and sign-in tokens are hidden from it in the network view, as far as they can be
  recognised by name.
- Windows are hidden from screenshots and screen sharing unless you ask otherwise.
- No debugging port is opened, so other web pages cannot reach it.
- Any program running as you can use it, and with it the sites you are signed in to in its windows.
- Logins are kept in `.conjure` in your user folder.

## Build it yourself

With [Rust](https://rustup.rs) installed, this puts `conjure.exe` in `plugin/server` and `~/.cargo/bin`:

    powershell -ExecutionPolicy Bypass -File build.ps1

`packaging/package.ps1` makes the downloads. GitHub does that for every release.

## Tests

    cargo test
    node tests/pages.mjs plugin\server\conjure.exe tests
    node tests/windows.mjs plugin\server\conjure.exe tests

The two scripts open real windows, and expect at least four screens.

## License

[MIT](LICENSE). The downloads include the licenses of the open-source parts.
