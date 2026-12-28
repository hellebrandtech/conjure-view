<p align="center">
  <a href="docs/ad.mp4"><img src="docs/banner.webp" width="100%" alt="Conjure View, the fast, light browser for AI. Asked to read a page, it hands the AI 7,186 characters where the usual way hands it 30,673. It fills in a coffee order in half a second. Then it turns into a cat."></a>
</p>

<p align="center">
  <b><a href="https://github.com/hellebrandtech/conjure-view/releases/latest">Download it free</a></b>
  &nbsp;·&nbsp; <a href="docs/ad.mp4">Watch the ad</a>, sound on
  &nbsp;·&nbsp; <a href="#install">Install</a>
</p>

A browser made for your AI: light on your computer, and light on what the AI has to read. It gets each
page as short text with numbered buttons and fields, so it can read, click, type and debug quickly. You
watch it work, with an orange ring where it clicks, on any of your screens, in a window of any shape.

<p align="center">
  <img src="docs/less.webp" width="32%" alt="4x less to read: one GitHub page is 7,186 characters with Conjure View and 30,673 the usual way.">
  <img src="docs/works.webp" width="32%" alt="Half a second: four fields, a checkbox and a button on an order form. Not sped up.">
  <img src="docs/shapes.webp" width="32%" alt="Any shape: four real windows, cut out as a cat, a ghost, a fish and a cactus.">
</p>

Works with **Claude Code, Claude Desktop, Codex and the ChatGPT desktop app**, on Windows. It is one
2 MB program written in Rust, using the WebView2 browser that comes with Windows 11.

## How fast, how light

Next to [Playwright MCP](https://github.com/microsoft/playwright-mcp), a popular way to give an AI a
browser, doing the same steps on the same PC:

| | Conjure View | Playwright MCP |
|---|--:|--:|
| This project's page, as the AI reads it | **7,186** characters | 30,673 |
| Hacker News, as the AI reads it | **6,765** characters | 44,575 |
| Tool descriptions the AI carries around | **5,945** characters | 21,857 |
| Fill in a form and send it | **0.5 s** | 1.2 s |
| First page on screen | **0.05 s** | 0.7 s |
| Next page on screen | 0.03 s | 0.03 s |
| Memory with one page open | **289 MB** | 542 MB |

Less to read means fewer tokens, and more room for your work. The words are still there: on every page
we tried, both tools gave the AI at least 96% of them. What goes is link addresses and layout.

The small print: times are the browser's part, and your AI's thinking comes on top. The first page is
that quick because a hidden window is kept ready. Both use the same kind of engine, so websites
themselves load about equally fast. Playwright does things this does not, such as uploads, several tabs
and other browsers. Measured on 26 December 2026 with Conjure View 0.3.4 and Playwright MCP
1.67.0-alpha; the script is [`tests/speed.mjs`](tests/speed.mjs).

## Things to say to it

> Conjure up this PDF on my other screen.

> Put my site on the tall monitor and tell me what looks broken.

> Fill in this form, but let me press the button.

> Make it a cat.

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

Then say "conjure up a cat". Or something useful.

## Or drive it yourself

    conjure show https://example.com
    conjure show C:\path\to\report.pdf --monitor 2 --size 900x1200 --at top-right
    conjure show https://example.com --id round --shape circle --size 400x400
    conjure list
    conjure quit

Drag any corner of a window to resize it. Move the mouse over a window for its buttons: move, resize (for
shapes without corners), camera, mute, close. The camera copies the whole window as a picture and saves it
in Pictures\conjure. A window comes to the front when it is shown or moved, and other windows can cover it
after that.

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
    node tests/speed.mjs plugin\server\conjure.exe

The scripts open real windows. The first two expect at least four screens; the last needs Chrome.

## License

[MIT](LICENSE). The downloads include the licenses of the open-source parts.

<br>

<p align="center"><img src="docs/again.webp" width="100%" alt="ok make it a cat again"></p>
