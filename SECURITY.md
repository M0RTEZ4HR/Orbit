# Security and recovery

Use only authorized accounts and trusted provider installations. Install the app in a directory that other users cannot modify. The startup toggle adds a per-user Windows Run entry pointing to the current executable. Disable it before moving that file.

## What stays on the PC

Only the floating button position and visibility are stored in the per-user registry value `HKCU\Software\Orbit\UI\FloatingV1`. Demo mode does not save this preference.

The saved vault lives under `%LOCALAPPDATA%\Codex Orbit`. The vault uses Windows [DPAPI](https://learn.microsoft.com/windows/win32/api/dpapi/nf-dpapi-cryptprotectdata) in current-user mode. Orbit creates its new private directories and staging files with a DACL for the current Windows SID. It checks for reparse points and requires local absolute drive paths. Keep other users out of existing or custom parent directories. This design assumes a trusted Windows session. Another process running as the same user can access the vault or active login.

The active Codex file and Antigravity provider storage keep their required formats. A CLI operation briefly creates a private `session-…` directory under the Orbit data directory, including a plaintext provider login during a usage read. The worker removes its directory on normal return, cancellation or handled error. After a crash, quit Orbit and any child CLI it started before reviewing leftover session directories. Never send those directories, a vault, a login file, or screenshots showing real accounts in a bug report.

The popup receives only display data and status codes. Account identity claims are metadata for consistency checks. Only the provider can authenticate a login. Orbit has no telemetry service. Login and refresh invoke the selected CLI, which can make network requests to its provider. Environment overrides and the native executable in your search path must be trusted. Login and timed-out operations are never automatically replayed by the RPC compatibility fallback.

## Switching and recovery

- Save the current login first. Do not run other account switchers simultaneously. Finish active work before confirming **Switch & restart**. Orbit requests a normal close and can force a recognized Codex Desktop process to exit after four seconds. Unsaved work may be lost. Open a new terminal session for CLI work.
- Orbit verifies the selected workspace, saves the prior login and compares the live state again before replacing it. It reads back the installed data and commits the new state only after verification. A failed verification or vault commit attempts a guarded rollback. If another process wrote to the same login, Orbit avoids overwriting that third state. These checks cannot make multiple independent files and Credential Manager into one crash-proof transaction.
- If a recovery warning appears, stop switching. Inspect the provider's account screen or `codex login status` locally. Use the provider's normal browser sign-in to recover if needed. Save the correct current sign-in again. Never share credential files as a troubleshooting step.
- The subscription date is an optional login snapshot. If a saved login expires, sign in again through the provider. Orbit never spends a reset credit.
- To uninstall, turn off launch at sign-in, quit Orbit and remove the EXE. The local vault remains until you delete it. Removing a saved profile does not revoke a login with a provider.

See [Codex authentication](https://developers.openai.com/codex/auth/) and the [Codex app-server protocol](https://developers.openai.com/codex/app-server/). Report issues with a minimal reproduction using demo data.
