# Using Gigapair

## Installation

Download from the [releases page](https://github.com/dopazo/gigapair/releases), or install from a terminal (below). Every package contains the desktop app (`gigapair-app`), the CLI (`gigapair`, alias `gpair`) and the background service (`gigapaird`), installed side by side.

| Platform | How |
| --- | --- |
| Windows | `gigapair-x86_64-pc-windows-msvc.msi`: installs to Program Files for all users, adds a **Gigapair** entry to the Start menu (and a desktop shortcut if you tick it), puts the CLI on the `PATH` and adds a firewall exception for the service. Asks for administrator rights |
| macOS 11+ (Apple silicon and Intel) | `gigapair-aarch64-apple-darwin.dmg` (Apple silicon) or `gigapair-x86_64-apple-darwin.dmg` (Intel): open it and drag **Gigapair** to Applications. The first launch needs one confirmation (see below). The CLI is inside the app; the shell installer below also works |
| Linux (x86_64, glibc 2.35+) | Debian, Ubuntu and derivatives: `gigapair-x86_64-unknown-linux-gnu.deb`, with `sudo apt install ./gigapair-x86_64-unknown-linux-gnu.deb`. Fedora 36 or newer: the `.rpm`, with `sudo dnf install ./gigapair-x86_64-unknown-linux-gnu.rpm`. Both add Gigapair to the application menu and install for all users; remove it with `sudo apt remove gigapair` (or `dnf remove`), which also deletes each user's login entry for the service but keeps contacts and received files. Any other distribution (including openSUSE, whose package names differ, and RHEL 9, Rocky and AlmaLinux 9, whose glibc is too old): the shell installer below, then run `gigapair-app` |
| Any | The `.zip`/`.tar.xz` archives: unpack and keep the four programs in the same folder |

### From a terminal

macOS and Linux:

```sh
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/dopazo/gigapair/releases/download/v0.1.0-beta.10/gigapair-installer.sh | sh
```

Windows (PowerShell): downloads the MSI and installs it with only a progress bar. Windows asks once for administrator rights (the UAC prompt, which you approve). After pasting, press Enter if the last line is still waiting at the prompt: copied text often lacks the final line break, and that line both installs and reports the result. The MSI is the recommended way, from a terminal too, because only the MSI adds the firewall exception:

```powershell
$msi = "$env:TEMP\gigapair.msi"; $log = "$env:TEMP\gigapair-install.log"
iwr https://github.com/dopazo/gigapair/releases/download/v0.1.0-beta.10/gigapair-x86_64-pc-windows-msvc.msi -OutFile $msi
$p = Start-Process msiexec -ArgumentList "/i `"$msi`" /passive /norestart /l*v `"$log`"" -Verb RunAs -Wait -PassThru; if ($p.ExitCode -in 0, 3010) { 'Gigapair installed.' } else { "Install failed (msiexec exit code $($p.ExitCode)). Log: $log" }
```

**Unattended (scripts, servers, AI agents).** Run from a prompt that already has administrator rights: nothing can approve a UAC prompt on your behalf, so a script that asks for one would wait forever. This version shows no window, and its output says what happened, so whoever runs it doesn't need to read the log:

```powershell
$v = 'v0.1.0-beta.10'
$msi = "$env:TEMP\gigapair.msi"; $log = "$env:TEMP\gigapair-install.log"
$admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
if (-not $admin) { 'Gigapair: run this from an administrator prompt (the MSI installs for all users).'; exit 1 }
iwr "https://github.com/dopazo/gigapair/releases/download/$v/gigapair-x86_64-pc-windows-msvc.msi" -OutFile $msi
$p = Start-Process msiexec -ArgumentList "/i `"$msi`" /qn /norestart /l*v `"$log`"" -Wait -PassThru
switch ($p.ExitCode) {
  0       { "Gigapair installed: $(& "$env:ProgramFiles\gigapair\bin\gigapair.exe" --version)" }
  3010    { 'Gigapair installed; restart Windows to finish.' }
  default {
    "Gigapair install failed: msiexec exit code $($p.ExitCode). Full log: $log"
    Select-String -Path $log -Pattern '^Error \d{4}\.' | Select-Object -Last 3 | ForEach-Object { $_.Line.Trim() }
    exit $p.ExitCode
  }
}
```

It ends with exit code 0 when Gigapair is installed, and otherwise with the code from `msiexec` (for example 1603, a fatal error; 1618, another installation is running), printing the installer's own error messages, such as:

```text
Gigapair install failed: msiexec exit code 1603. Full log: C:\Users\me\AppData\Local\Temp\gigapair-install.log
Error 1925. You do not have sufficient privileges to complete this installation for all users of the machine.  Log on as administrator and then retry this installation.
```

`exit` ends the PowerShell session: run it as a script (`powershell -File install.ps1`) or with `powershell -Command`, not pasted into a window you want to keep. A new terminal is needed to find `gigapair` on the `PATH`; the full path is `C:\Program Files\gigapair\bin\gigapair.exe`.

The commands name a version because so far there are only pre-releases, which GitHub never marks as *latest*; use the newest one from the [releases page](https://github.com/dopazo/gigapair/releases). From the first stable release, `releases/latest/download/...` will always point to the newest.

The shell installer puts the programs in your user folder, `~/.cargo/bin`, and adds it to your `PATH`; it needs no administrator rights. They never update themselves: Gigapair contacts nothing but your contacts and the relay.

**Windows without administrator rights.** If you can't install the MSI, a PowerShell installer installs for your user only, in `%USERPROFILE%\.cargo\bin`:

```powershell
powershell -ExecutionPolicy Bypass -c "irm https://github.com/dopazo/gigapair/releases/download/v0.1.0-beta.10/gigapair-installer.ps1 | iex"
```

It adds no Start menu entry (start the app with `gigapair-app`) and no firewall exception: Windows asks the first time the service runs, and allowing it needs an administrator. Without the exception, contacts can't open a connection to this computer directly, so more transfers go through a relay and may be slower. Prefer the MSI.

Not available yet: AppImage, Flatpak, an AUR package for Arch, winget, Scoop, Homebrew and `cargo install`. They are planned for later releases.

Every release includes SHA-256 checksums (`sha256.sum` and one `.sha256` per file) and [GitHub build attestations](https://docs.github.com/en/actions/security-for-github-actions/using-artifact-attestations). To verify a download:

```sh
gh attestation verify <downloaded-file> --repo dopazo/gigapair
```

On Linux the desktop app needs the usual desktop libraries (Vulkan driver, `libxkbcommon`, `fontconfig`), present on any desktop install.

### macOS app and command line

The DMG holds `Gigapair.app`, which contains the four programs. To use the CLI from a terminal, link it once:

```sh
sudo ln -s /Applications/Gigapair.app/Contents/MacOS/gigapair /usr/local/bin/gigapair
sudo ln -s /Applications/Gigapair.app/Contents/MacOS/gpair /usr/local/bin/gpair
```

### Unsigned binaries

v1 binaries are not code-signed, so your operating system will warn you the first time you run them:

- **Windows (SmartScreen):** click **More info**, then **Run anyway**.
- **macOS (Gatekeeper):** the DMG and the app are not notarized, so the first launch is blocked. Open **Gigapair** once, then go to **System Settings → Privacy & Security**, scroll down to the message about Gigapair and click **Open Anyway**; or run `xattr -dr com.apple.quarantine /Applications/Gigapair.app`. It is asked only once.
- **Linux:** no signing warning.

The shell and PowerShell installers download with `curl`/`irm`, which don't mark files as downloaded from the internet, so they usually avoid these warnings.

## Features (v1)

- Send single files, multiple files or whole folders to a paired contact, by drag and drop or file picker.
- One-time pairing with a code shown as text and as a QR, confirmed with a 4-word fingerprint on both sides.
- End-to-end encryption with QUIC / TLS 1.3. Each device is identified by an Ed25519 public key.
- BLAKE3 verification of every block as it arrives, and of the whole file by the time the last one lands. A file is never marked complete unless its root hash matches.
- Automatic resume after network drops, app restarts and reboots.
- Works behind NAT and CGNAT: direct connection with hole punching, encrypted relay as a fallback.
- Always shows whether a transfer is **direct** or **via relay**, and which relay is used. Before sending through a relay it asks, since that is usually much slower.
- Transfer queue with progress, time left, current, average and peak speed, a graph of the last minute, pause, resume and cancel. The history keeps each transfer's average and peak speed.
- Receiver approval by default; per-contact **auto-accept** for trusted devices and servers.
- Free-space check before accepting a transfer.
- Desktop notifications, sounds (desktop app only), tray icon and transfer history.
- Full-featured CLI and a background service for headless machines.
- Windows 10/11, macOS (Apple Silicon and Intel) and Linux (Wayland and X11).

Not in scope for v1: one-to-many or swarm transfers, cloud storage or store-and-forward when the receiver is offline, two-way folder sync, video compression and mobile apps.

## Desktop app

1. **Pair:** click **Add contact**. A code is ready under **Start here**: copy it and send it (or a photo of the QR) to the other person by any channel. They paste it in **Add contact → I have a code**. Check that the 4-word fingerprint matches on both screens and name the contact.
2. **Send:** drag files or folders onto the contact (in the list on the left, or anywhere on its page), or use **Choose files…** (Ctrl+O, ⌘O on macOS). Sending to an offline contact queues the transfer until it comes back.
3. **Receive:** accept the incoming request, shown at the top of every page, or turn on **Manage contact → Accept its transfers automatically**.

   While data moves, the contact's page shows the time left, the speed now, on average and at its peak, and a graph of the last minute. Pauses and waits don't count towards the average. **Cancel** asks first if data that already arrived would be deleted.
4. **If there is no direct connection:** the transfer waits and the sending device asks, with what to check first and a short explanation of what a relay is. **Try direct again** looks for one again; **Continue through the relay** goes ahead. If a direct connection appears meanwhile, the transfer starts on its own. To never be asked, turn off **Settings → Network → Ask before using a relay**.
5. **Find it later:** **History** lists finished transfers, with a search box (name or contact) and filters, and the average speed of each. **Details** shows the files, when it ran, its average and peak speed and the time spent transferring, the whole error and where the files are; **Show in folder** opens the file manager with them selected; **Remove from history** deletes one entry. The contact's page shows the last few transfers with it.

Keyboard shortcuts are listed in Settings: Ctrl+O / Ctrl+Shift+O to send files or a folder, Ctrl+1…9 to open a contact, Ctrl+N to add one, Ctrl+F to search the history, Ctrl+, for the settings (⌘ instead of Ctrl on macOS). Fields in Settings are saved with Enter or on leaving them; Esc cancels a rename or closes a question.

**Updating:** **Settings → About → Check for updates**. On Windows (installed with the MSI), **Update now** does the rest: it downloads the update, closes Gigapair, installs it after Windows asks for permission, and opens Gigapair again. Transfers pause and continue on their own. On other systems the button opens the download page. To hear about new versions without looking, turn on **Tell me about new versions** there (`gigapair config set auto_check_updates on`): Gigapair then asks GitHub once a day, and shows a notification and a line in the app. It is off by default and never installs anything on its own.

**Notifications:** on Windows, and on Linux desktops whose notifications have buttons, you can **Accept** or **Decline** a transfer from its notification, and open a received file's folder with **Show in folder**. On Windows, clicking the notification itself opens Gigapair.

Settings has four tabs: **General**, **Network**, **Advanced** and **About**. The app and its notifications are in English or Spanish: **Settings → General → Language** follows the system unless you choose one. The upload limit is in MB/s there (`upload_limit_kib`, in KiB/s, in the CLI). When a change only applies after the service restarts, a **Restart now** button appears; transfers continue on their own.

Closing the window keeps Gigapair in the system tray (the notification area on Windows, the panel on Linux), showing the overall progress. Click the tray icon to bring the window back; quit from its menu. Quitting the app doesn't stop transfers: the background service keeps them going. To make the close button quit instead, turn off **Keep Gigapair in the tray** in Settings (`gigapair config set close_to_tray off`). Launching the app again while it's in the tray shows the existing window. `gigapair-app --background` starts it in the tray without opening the window.

On Linux the tray icon uses the StatusNotifierItem standard: KDE, COSMIC, Xfce, Cinnamon and most panels show it; GNOME needs the "AppIndicator and KStatusNotifierItem Support" extension. Without a tray, closing the window quits the app.

## CLI

The CLI binary is `gigapair` (optional short alias: `gpair`). Every command accepts `--home <dir>`, to keep all data in another folder (see [Where data is stored](#where-data-is-stored)), and `--help`.

| Command | Description |
| --- | --- |
| `gigapair pair [--name <name>] [--yes]` | Show this device's pairing code as text and as a QR, and wait for the other device to use it |
| `gigapair pair <code> [--name <name>] [--yes]` | Add a contact from the other device's code |
| `gigapair contacts [list]` | List contacts, with online status and auto-accept |
| `gigapair contacts rename <contact> <name>` | Rename a contact |
| `gigapair contacts remove <contact>` | Remove a contact |
| `gigapair contacts trust <contact> --auto-accept on\|off` | Accept transfers from this contact without asking (e.g. a server) |
| `gigapair send <contact> <paths...> [--no-wait]` | Send files or folders and show the progress; `--no-wait` returns right away |
| `gigapair requests` | List incoming transfers waiting for an answer |
| `gigapair accept <id> [--to <folder>]` | Accept a request, into the download folder or `--to` another one |
| `gigapair reject <id>` | Reject a request |
| `gigapair status [--watch]` | Active transfers, with current, average and peak speed, time left and connection type; `--watch` refreshes until Ctrl+C |
| `gigapair history [--limit <n>] [--clear] [--remove <id>]` | Finished transfers (the last 50 by default); `--clear` deletes the history, `--remove` one entry. Received files stay; the unfinished data of a failed download is deleted |
| `gigapair show <id>` | One transfer's details: its files and where they are on this device |
| `gigapair pause <id>` / `resume <id>` | Pause or resume a transfer |
| `gigapair cancel <id>` | Cancel a transfer |
| `gigapair relay allow <id>` / `relay retry <id>` | For an outgoing transfer that waits because there is no direct connection: send it through the relay anyway, or look for a direct connection again |
| `gigapair retry <id>` | Send a failed or cancelled transfer again |
| `gigapair config get [<key>]` | Show one setting, or all of them |
| `gigapair config set <key> <value>` | Change a setting; an empty value resets an optional one |
| `gigapair service install` / `uninstall` | Start the service at login (and now) / stop starting it at login |
| `gigapair service start` / `stop` / `status` | Start, stop or check the service |
| `gigapair logs` | Show where the log files are (service and desktop app) |
| `gigapair reset [--yes]` | Delete everything Gigapair keeps on this device (see [Deleting your data](#deleting-your-data)); asks you to type `delete` unless `--yes` |
| `gigapair --version` | Print the version |

In `pair`, `--name` names the new contact (asked if missing) and `--yes` skips the four-word confirmation, for scripts.

A contact can be named by its name (any case), the start of its name, or the start of its node id (4+ characters). A transfer can be named by the first characters of its id, as long as they match only one.

### Examples

**Pair two devices.** On the first device, show a code and wait:

```sh
gigapair pair
```

On the second, use that code. Both show the same four words; confirm only if they match:

```sh
gigapair pair gp1-… --name "Studio Mac"
```

**Send** a file, several files or a folder. Progress is shown until the transfer ends (Ctrl+C stops watching; the transfer keeps going):

```sh
gigapair send "Studio Mac" interview.mov
gigapair send studio cut-a.mov cut-b.mov notes.txt   # "studio" matches "Studio Mac"
gigapair send "Studio Mac" "D:\Footage\Season 2"
gigapair send "Studio Mac" big-archive.tar --no-wait # queue it and return
```

**Receive.** List what's waiting, then accept or reject by id:

```sh
gigapair requests
#   5a861ebe  ← Studio Mac  photo-library-2025.zip  Awaiting your answer  0 B/860.0 MB (0.0%)

gigapair accept 5a86                  # into the download folder
gigapair accept 5a86 --to D:\Incoming # somewhere else
gigapair reject 5a86
```

**Follow and control transfers:**

```sh
gigapair status --watch
#   633efa0e  → Studio Mac  Season 2 raw footage/  Transferring  620.0 MB/3.2 GB (19.4%)  6.1 MB/s  ETA 6m 58s  [direct]

gigapair pause 633e
gigapair resume 633e
gigapair cancel 633e
gigapair retry 633e                   # send a failed or cancelled transfer again
gigapair history --limit 10
```

**Manage contacts:**

```sh
gigapair contacts                     # list, with online status and auto-accept
gigapair contacts rename "Studio Mac" "Edit Suite"
gigapair contacts trust "Edit Suite" --auto-accept on
gigapair contacts remove "Edit Suite"
```

**Settings.** `config get` lists them all; an empty value resets an optional one:

```sh
gigapair config get
gigapair config set download_dir D:\Incoming
gigapair config set upload_limit_kib 20000    # about 20 MB/s; 0 is unlimited
gigapair config set direct_only true          # file data never goes through a relay (setup still does)
gigapair config set ask_before_relay false   # don't wait for an answer when only a relay works (servers, scripts)
gigapair config set relay_url https://relay.example.com
gigapair config set relay_url ""              # back to the public relays
gigapair config set verify_on_disk true        # read each received file back from disk before finishing it
gigapair config set congestion_local bbr      # sending pace on the same network (default cubic); restart the service to apply
gigapair config set congestion_internet bbr   # the same over the internet or a relay (default cubic)
```

Settings: `device_name`, `download_dir`, `keep_awake`, `notifications`, `sounds`, `auto_check_updates` (off by default), `close_to_tray`, `theme` (`system`, `light` or `dark`), `language` (`system`, `en` or `es`; the app and its notifications, not the CLI), `direct_only`, `ask_before_relay`, `relay_url`, `discovery`, `upload_limit_kib`, `congestion_local` and `congestion_internet` (`cubic` or `bbr`), `verify_on_disk`, `max_parallel_downloads` and `key_storage`. Some apply after the service restarts.

**Service and logs:**

```sh
gigapair service status
gigapair service install              # start gigapaird at login, and now
gigapair service stop
gigapair logs                         # where the log files are
```

### Other programs

| Program | Options |
| --- | --- |
| `gigapair-app` | `--background`: start in the tray without opening the window. `--verbose`: also log to the terminal |
| `gigapaird` | `--home <dir>`: keep all data in another folder. `--verbose`: also log to the terminal. `--version` |

The app and the CLI start `gigapaird` on their own when it isn't running, so it rarely needs to be started by hand.

## Headless server

A machine that only receives (a home server, a NAS, a render node) needs only the CLI and the service; the desktop app installed next to them is simply never started. Linux is the best fit today; see [Limitations](#server-limitations) for Windows and macOS.

**1. Install** with the shell installer (Linux, macOS) or the unattended MSI script (Windows), as in [From a terminal](#from-a-terminal):

```sh
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/dopazo/gigapair/releases/download/v0.1.0-beta.10/gigapair-installer.sh | sh
```

**2. Start the service at boot:**

```sh
gigapair service install
loginctl enable-linger $USER      # Linux: run without anyone logged in
```

**3. Pair it and let it receive on its own.** On your desktop, click **Add contact** (or run `gigapair pair`) and copy the code; then, on the server:

```sh
gigapair pair <code-from-your-desktop> --name "Workstation"
gigapair contacts trust Workstation --auto-accept on
gigapair config set download_dir /srv/incoming
```

Check that both sides show the same four words before confirming: that check is what proves no one intercepted the code.

**4. Check it:** `gigapair status` shows whether the service runs and what it is receiving, and `gigapair history` what arrived.

Without a desktop session there is usually no keyring, so the node key is stored in a file readable only by its user (see [Where data is stored](#where-data-is-stored)).

Example `config.toml`:

```toml
download_dir = "/srv/incoming"
keep_awake = true

[[contacts]]
name = "workstation"
node_id = "<node id>"
auto_accept = true
```

To use BBR over the internet, run `gigapair config set congestion_internet bbr`. If you write it in the file yourself, also add `settings_version = 1` at the top: without it, `bbr` counts as the old default and is read as `cubic`.

The service uses each platform's native mechanism:

| Platform | Mechanism |
| --- | --- |
| Linux | systemd user unit (with `loginctl enable-linger` to run without a login) |
| macOS | LaunchAgent in `~/Library/LaunchAgents` |
| Windows | Start at login (`HKCU\...\Run`, no administrator rights needed) |

### Server limitations

| Limitation | Effect |
| --- | --- |
| Windows: the service starts when its user **logs in** (`HKCU\...\Run`), not as a Windows Service | After a reboot, nothing is received until that user signs in |
| macOS: a LaunchAgent runs only in a logged-in session | Same as on Windows |
| Linux builds are x86_64 with glibc 2.35+ only | No ARM (Raspberry Pi, most NAS), no musl (Alpine), no older distributions such as RHEL 8 or 9 (glibc 2.34) |
| The service runs as a user, not as a system account | Run it as a dedicated user (for example `gigapair`) if the machine is shared |
| Windows without the MSI (PowerShell installer): no firewall exception | More transfers go through a relay; install the MSI instead |
| Two devices on the same router but on different Wi-Fi networks (or Wi-Fi and cable) that the router keeps apart | The transfer goes through a relay; connect both to the same network |

A Windows Service, a Linux system unit with a dedicated user and settings in `/etc/gigapair`, and ARM Linux builds are planned.

## Where data is stored

| Data | Windows | macOS | Linux |
| --- | --- | --- | --- |
| Config (`config.toml`) | `%APPDATA%\gigapair\Gigapair\config\` | `~/Library/Application Support/dev.gigapair.Gigapair/` | `~/.config/gigapair/` |
| Database (contacts, queue, history) | `%LOCALAPPDATA%\gigapair\Gigapair\data\` | `~/Library/Application Support/dev.gigapair.Gigapair/` | `~/.local/share/gigapair/` |
| Logs | `%LOCALAPPDATA%\gigapair\Gigapair\data\logs\` | `~/Library/Logs/Gigapair/` | `~/.local/state/gigapair/` |
| Node private key | Credential Manager | Keychain | Secret Service (GNOME Keyring, KWallet) |
| Default downloads | `%USERPROFILE%\Downloads\Gigapair\` | `~/Downloads/Gigapair/` | `~/Downloads/Gigapair/` |
| In-progress data | `.gigapair-partial\` in the destination folder | same | same |

If no keyring is available (headless servers), the key is stored in a file with `0600` permissions in the data folder; set `key_storage = "file"` to choose this explicitly.

### Deleting your data

Uninstalling Gigapair keeps all of the above, so reinstalling or updating (which uninstalls the old version) keeps your contacts. To delete it, use **Settings → Delete this device's data** in the app, or `gigapair reset`, before uninstalling:

- It deletes your contacts, this device's identity (the node key, from the keyring too), the transfer history and queue, the settings and the logs, and removes the start at login.
- Transfers in progress are cancelled. Contacts aren't told anything: to them this device just appears offline, so they don't learn that you reset or uninstalled Gigapair. They can remove it from their own list.
- Received files are never deleted.
- The app closes when it's done. Using Gigapair again afterwards means pairing every contact again.

With `--home` or `GIGAPAIR_HOME`, it deletes that instance's folders and leaves the start at login alone.

## Logs

The service and the desktop app each write one file per day to the logs folder (`gigapaird.YYYY-MM-DD.log` and `gigapair-app.YYYY-MM-DD.log`), keeping the last 7 days. Crashes are recorded there too, with a backtrace. `gigapair logs` prints the folder and its newest files, and **Settings → Logs folder → Open** opens it. Logs never leave the computer and never contain keys or pairing codes: attach them when reporting a problem.

For more detail, set `GIGAPAIR_LOG` before starting the service or the app, for example `GIGAPAIR_LOG=debug` (PowerShell: `$env:GIGAPAIR_LOG = "debug"`), or `info,gigapair_core=debug` for only Gigapair's own messages. A service that is already running keeps its level until it is restarted. `gigapair-app --verbose` and `gigapaird --verbose` also print the log to the terminal.

Setting the `GIGAPAIR_HOME` environment variable (or passing `--home <dir>` to `gigapair` and `gigapaird`) keeps everything under one folder instead. This is how you run two instances on one computer.
