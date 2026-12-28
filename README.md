<p align="center"><img src="docs/images/orbit-140-poster.png" width="100%" alt="Orbit 1.4.0 for Windows. A Codex account popup with quota rings, chat activity and private Telegram controls."></p>

<h1 align="center">Orbit 1.4.0</h1>
<p align="center">A Windows tray app for ChatGPT accounts in Codex and separate Antigravity profiles.<br>
Built in Rust by <a href="https://github.com/M0RTEZ4HR">M0RTEZ4HR</a> · Windows 10 / 11 x64 · MIT</p>

<p align="center">
  <a href="https://github.com/M0RTEZ4HR/Orbit/releases/download/v1.4.0/Orbit-1.4.0-windows-x64.zip"><strong>Download for Windows</strong></a> ·
  <a href="https://github.com/M0RTEZ4HR/Orbit/releases/download/v1.4.0/Orbit.exe">Portable EXE</a> ·
  <a href="https://github.com/M0RTEZ4HR/Orbit/releases/tag/v1.4.0">Release notes &amp; checksums</a> ·
  <a href="README.fa.md">راهنمای فارسی</a> · <a href="README.ar.md">الدليل العربي</a>
</p>

Orbit puts your remaining Codex quota, reset times and account switcher in one popup. The floating circle shows how much quota you have left. Drag it anywhere in the desktop work area and click it to open Orbit. Changing the ChatGPT account that Codex uses leaves your browser session alone.

**New here?** [Set up an account](#get-started) or launch `Orbit.exe --demo` to try the controls with fictional profiles. [Set up Telegram](docs/automation.md#telegram) when you want remote access.

## What’s new in 1.4.0

| Feature | Where to find it | What it does |
| --- | --- | --- |
| Automatic switching | Automation → Switching | Leave switching manual, pick the account with the most quota left, or follow the list in round-robin order. |
| Chat activity | Automation → Chats | Filter recent chats by activity and see the model and effort reported by Codex. Estimated activity carries a **Likely active** label. |
| Reasoning controls | Chats → Reasoning effort | Pick a level from the selected model’s catalog. Orbit shows whether Codex applied the change or saved it for a later turn. |
| Auto-continue | Chats → Auto-continue | Request a new turn on unfinished work after a verified automatic switch. Use the built-in instruction or save a custom message per chat. |
| Telegram menu | Automation → Telegram | Control linked chats from a private menu in English, Persian or Arabic. Use **Back** to navigate within the same message. |

<p align="center">
<img src="docs/images/chats-140.png" width="30%" alt="Chat list with running, waiting and estimated activity">
<img src="docs/images/reasoning-140.png" width="30%" alt="Quick reasoning controls for a sample chat">
<img src="docs/images/telegram-140.png" width="30%" alt="Private Telegram bot setup before connecting">
</p>

**All images use demo data or empty screens.** The screenshots show examples of available reasoning levels. Your model and account determine which levels appear. Live updates require a compatible running session. Orbit only shows a successful live change after Codex confirms it.

[Switching and reasoning guide](docs/automation.md) · [Bot setup and commands](docs/automation.md#telegram) · [Full-size launch poster](docs/images/orbit-140-poster.png)

## Language options

Choose **Settings → Language → العربية** for an Arabic interface. English is the default on a fresh install. You can select English, فارسی or العربية directly, and Orbit remembers your choice. Existing Persian settings carry over.

<p align="center">
  <img src="docs/images/orbit-ar.png" width="270" alt="Arabic dashboard with fictional ChatGPT accounts for Codex">
  <img src="docs/images/settings-ar.png" width="270" alt="Arabic settings showing the three language options">
</p>

All screenshots use fictional profiles or an empty account list.

## First launch and privacy

**Orbit ships with no saved accounts.** The first screenshot below shows the downloaded app on its first launch with no local profiles. All accounts, email addresses and quota figures in the other screenshots are fictional.

<p align="center">
  <img src="docs/images/first-launch.png" width="250" alt="First launch of Orbit with an empty account list and the Your first account prompt">
  <img src="docs/images/orbit-en.png" width="250" alt="Demo dashboard with four fictional profiles and sample quotas">
  <img src="docs/images/detail-en.png" width="250" alt="Sample profile with fictional reset times and plan details">
</p>

Orbit protects saved profiles and bot settings for your Windows user. The download contains no profiles, linked chats or bot credentials. An upgrade on the same PC can reopen your existing local data. Account sign-in and quota requests contact your provider. If you enable Telegram, commands and status summaries travel through Telegram, including chat numbers, model identifiers, effort levels and remaining quota. Orbit leaves account names, transcripts, prompts and login credentials out of these summaries. See [security and recovery](SECURITY.md).

**Try it without signing in.** Run `Orbit.exe --demo` to explore sample profiles. Switching in demo mode only changes the preview.

## Get started

1. **Open Orbit.** Extract the [Windows ZIP](https://github.com/M0RTEZ4HR/Orbit/releases/download/v1.4.0/Orbit-1.4.0-windows-x64.zip) into your own folder and run `Orbit.exe`. The portable build is unsigned. If upgrading, quit the previous Orbit from the tray first. If you use automatic startup, switch it off in the old version and back on in the new version.
2. **Save your first profile.** Select Codex or Antigravity. Choose **Save current sign-in** if already signed in, or **Sign in with browser**. Browser sign-in and live quota checks need the provider's installed CLI.
3. **Add another profile.** Select **Add account → Browser sign-in** and complete the provider's sign-in. Give each workspace its own sign-in. Open a card to edit its label or reorder the list.
4. **Switch accounts.** Save your work, choose **Switch** on the destination card and confirm. On supported Codex installations, **Switch & restart** closes Desktop, checks the local selection and opens Desktop automatically. Check the active card. If Orbit requests a manual reopen, launch Desktop again.
5. **Read the rings.** Each percentage shows remaining quota. Click the card for local reset times down to the second. Press **F5** to refresh. **Due** means the reset time has passed and a new reading is needed. A dash means data is unavailable.

> [!WARNING]
> After confirmation, Orbit may force Codex Desktop to exit if it is still running after four seconds. Finish active tasks first. CLI sessions already in progress can retain their earlier login. Start a new session after switching. Antigravity switches independently.

<p align="center">
  <img src="docs/images/add-en.png" width="310" alt="Ways to add a profile">
  <img src="docs/images/switch.png" width="310" alt="Confirm the destination and save your work before restarting">
</p>

## Floating button

<img src="docs/images/floating.png" width="56" align="left" alt="Orbit floating button with a sample quota of 78 percent">

Drag the circle anywhere in the work area. It stays where you release it. Click the circle to open the account panel beside it and see the active plan. The ring shows the remaining percentage for the window chosen in Settings. Orbit remembers the position on this PC. The button uses per-pixel transparency to keep its edge smooth on light and dark backgrounds.

**Refresh** or **F5** checks the selected service on the home screen or just one profile in its details. The arrows spin during the check. Orbit stays available when Codex closes. Closing the popup leaves the button and tray icon running. Right-click either one to quit or toggle the button. You can also switch it off in **Settings → Floating button**.

## Make it yours

Orbit starts in English with **Midnight**. Select the gear to choose **Pearl**, **Rose** or **Ocean**, switch to right-to-left Arabic or Persian, hide names and emails, select the tray percentage or set a low-quota reminder. Automatic checks run every five minutes from the account list, even when hidden, unless disabled.

<p align="center">
  <img src="docs/images/settings-en.png" width="190" alt="Midnight settings">
  <img src="docs/images/light.png" width="190" alt="Pearl theme">
  <img src="docs/images/rose.png" width="190" alt="Rose theme">
  <img src="docs/images/ocean.png" width="190" alt="Ocean theme">
</p>

| Action | Shortcut |
| --- | --- |
| Navigate and select | Tab, Shift+Tab, Enter |
| Scroll accounts | Wheel, Page Up or Page Down |
| Go back or hide | Esc |
| Open or quit | Click the tray icon to open, right-click to quit |

## Compatibility and privacy

- Codex requires a file-backed ChatGPT sign-in. Desktop and the CLI must use the same Codex home. API keys, managed external logins and keyring-only storage are unsupported. With no detected Desktop installation, switching applies to new CLI sessions.
- Orbit uses your installed provider tools. For custom installations, point `CODEX_CLI_PATH` or `ANTIGRAVITY_EXECUTABLE` at a trusted native executable. Provider sign-in and quota checks may require network access.
- Only add accounts you are authorized to use. Saved profiles are encrypted for the current Windows user. Orbit has no telemetry service. Read [security and recovery](SECURITY.md) before sharing diagnostics. Use demo mode for screenshots.
- Quotas, reset credits and plan dates depend on information the provider supplies. The plan date reflects the login snapshot. Orbit never redeems credits.

## Performance and source

The x64 executable draws the interface with native Windows APIs. A separate worker handles provider requests so that the popup can keep updating its countdowns. In a local benchmark, saving eight synthetic profiles together took **6.91 ms** at the median across 21 writes. This measures local storage only. Provider requests and Desktop startup take additional time. See [methods and measurements](docs/engineering.md).

[Download the v1.4.0 source](https://github.com/M0RTEZ4HR/Orbit/releases/download/v1.4.0/Orbit-1.4.0-source.zip). To build, install stable Rust for Windows x64 MSVC, Visual Studio C++ Build Tools and a Windows SDK. Run from the source folder in PowerShell.

```powershell
.\scripts\verify.ps1
.\dist\Orbit.exe --demo
```

The script runs formatting, Clippy, unit tests, simulated CLI and Desktop scenarios, a release build and an isolated self-test. Add `-Ui` for the interactive demo check or `-InstalledCli` for a Codex handshake in an empty temporary home.

## Feedback

Use [GitHub Issues](https://github.com/M0RTEZ4HR/Orbit/issues) for reproducible problems. Include your Orbit version and Windows version. Reproduce issues in demo mode when possible and remove personal details from all reports.

---

[MIT license](LICENSE) · [Third-party notices](THIRD-PARTY-NOTICES.txt) · [Security](SECURITY.md)

Orbit is independent of OpenAI and Google.
