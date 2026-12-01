# Install Nova

Nova runs on a Mac with Apple silicon (M1 or later) and on Windows 10 or 11 (x86_64). It installs for your user only,
with no admin rights, and updates itself.

## The one-line install

**Mac:** open Terminal and paste:

```sh
curl -fsSL https://github.com/naidx0/nova/releases/latest/download/install.sh | sh
```

**Windows:** open PowerShell (Start menu, type "PowerShell") and paste:

```powershell
irm https://github.com/naidx0/nova/releases/latest/download/install.ps1 | iex
```

What it does:

1. Downloads the newest build from [the releases page](https://github.com/naidx0/nova/releases/latest).
2. Checks its SHA-256 against the published checksum, and stops if they differ.
3. Installs it:
   - on a Mac, as `Nova.app` in `~/Applications`;
   - on Windows, in `%LOCALAPPDATA%\Programs\SequenceNova`, with a Nova shortcut in the Start menu.
4. Opens Nova on its first-run screens.

Running it again installs the newest version over the old one and keeps your data.

## Without a terminal

1. Open [the latest release](https://github.com/naidx0/nova/releases/latest) and download the file for your computer:
   - Mac: `Nova-aarch64-apple-darwin.zip`;
   - Windows: `Nova-x86_64-pc-windows-msvc.zip`.
2. Unzip it.
   - **Mac:** drag `Nova.app` into Applications.
   - **Windows:** move the folder somewhere permanent and open `sequence.exe`.

The builds aren't signed yet ([SIGNING.md](SIGNING.md)), so the first open asks once:

- **Mac:** macOS says it can't check Nova for malicious software. Click Done. Then open System Settings > Privacy & Security,
  scroll down to the message about Nova and click **Open Anyway**.
- **Windows:** SmartScreen says "Windows protected your PC". Click **More info**, then **Run anyway**.

The one-line install avoids the Mac prompt: a file `curl` downloads isn't flagged.

## Updates

Nova checks for a new release on its own and shows an alert in the bottom-right corner when one is ready. Settings >
General shows the version you run, lets you pick another release, and turns the automatic check on or off. An update
is checked against its SHA-256 and goes in the next time Nova starts.

## Start over or uninstall

**Start over with no data** (chats, settings, sign-ins). This lists what it will remove and asks once:

- Mac:

  ```sh
  curl -fsSL https://github.com/naidx0/nova/releases/latest/download/install.sh | sh -s -- --fresh
  ```

- Windows:

  ```powershell
  & ([scriptblock]::Create((irm https://github.com/naidx0/nova/releases/latest/download/install.ps1))) -Fresh
  ```

**Uninstall:** quit Nova, then delete the app.

- Mac:
  - The app: `~/Applications/Nova.app`.
  - Your data, if you want it gone too:
    - `~/Library/Application Support/app.sequence.next`;
    - `~/.sequence`.
- Windows:
  - The app: the `%LOCALAPPDATA%\Programs\SequenceNova` folder and the Start menu's Nova shortcut.
  - Your data, if you want it gone too:
    - `%APPDATA%\app.sequence.next`;
    - `%LOCALAPPDATA%\app.sequence.next`;
    - `%USERPROFILE%\.sequence`.

## More options

Pass these flags to the installer:

- `--prefix <folder>`: install somewhere else (Windows: `-Prefix`).
- `--no-open`: don't open Nova afterwards (Windows: `-NoOpen`).
- `--dry-run`: say what it would do, and stop (Windows: `-DryRun`).

On a Mac, add flags after `sh -s --`. On Windows, use the `& ([scriptblock]::Create(...))` form shown above.

## If something goes wrong

- **"Nova needs a Mac with Apple silicon".** Intel Macs aren't supported.
- **A checksum mismatch.** The download was cut short or changed on the way. Run the command again.
- **Anything else:** [open an issue](https://github.com/naidx0/nova/issues). Include your OS version and what the
  installer printed.
