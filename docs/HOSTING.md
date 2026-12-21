# Host a Rusty Hammer editing server

Use this guide to work on **one shared VMF** with other mappers. Everyone uses Rusty Hammer to connect. A playable Garry's Mod server is a separate program.

| Choose | Where the map lives | How people join |
| --- | --- | --- |
| [Temporary room](#temporary-room) | On the host's PC while the editor is open | Room address and code |
| [Persistent server](#persistent-server-on-windows) | In the server's data folder while `rh-server` runs | Server address, one-time invitation, then a personal login |

## Temporary room

This is the quickest way to work together on a trusted network. Everyone needs the [Windows editor](https://github.com/Iimpro608/RustyHammer/releases/latest). You can skip the server build below.

1. **Host** — Open and save the VMF. Choose **Online → A room on my computer…**, enter your name and click **Open the room**.
2. **Host** — Open **Online → People and address** and share the reachable address and room code privately.
3. **Teammate** — Choose **Online → Join a friend’s room…**. Enter the address, room code and your name, then connect.
4. **Host** — Keep the editor open while others work. Choose **Online → Close the room…** to save the map and disconnect everyone.

## Persistent server on Windows

The standalone server keeps running when you close your editor. The host PC must stay awake and the server process must remain running. The v0.9.2 Windows ZIP contains the editor and MCP bridge. Build the separate `rh-server.exe` once on the host or another Windows x64 computer.

### 1. Build the server

Install Git, [Rust](https://rustup.rs/) with the MSVC toolchain, Visual Studio C++ Build Tools and a Windows SDK. Open PowerShell in a folder where you keep source code. These commands use the source tag that matches the v0.9.2 editor.

```powershell
git clone --depth 1 --branch v0.9.2 https://github.com/Iimpro608/RustyHammer.git RustyHammer-0.9.2
Set-Location .\RustyHammer-0.9.2
cargo build --release --locked -p rh-server --bin rh-server
```

If you already have the matching source tree, run just the Cargo command from its root. The executable is at `target\release\rh-server.exe` unless you set a custom Cargo target directory.

### 2. Prepare a local test

Start in the source folder from step 1. For the first run, use a **new, empty folder** outside the repository. The following block creates a local-only configuration so you can register the owner before allowing other computers to connect.

```powershell
$serverDir = Join-Path $HOME 'RustyHammerServer'
if (Test-Path -LiteralPath $serverDir) { throw 'Choose a new server folder or use your existing installation.' }
New-Item -ItemType Directory -Path $serverDir | Out-Null
Copy-Item -LiteralPath .\target\release\rh-server.exe -Destination $serverDir
Set-Location -LiteralPath $serverDir
New-Item -ItemType Directory -Path .\data\map -Force | Out-Null
'address = "127.0.0.1"', 'port = 41414' | Set-Content -Encoding ASCII -Path .\server.toml
```

Copy **one** `.vmf` into `data\map\`. Keep your original elsewhere. If several VMFs are present, the server picks the most recently modified one. You can also leave the folder empty and send a map from the editor after signing in.

### 3. Start the server and claim ownership

Run this in the server folder and leave the console open.

```powershell
.\rh-server.exe
```

1. Find the first **owner invite** in the console or `data\owner-invite.txt`. Keep it private. The console messages are in Russian. Look for `Код приглашения хозяина`.
2. On the same PC, open Rusty Hammer. Choose **Online → Connect to a server…** or use the server button on the start screen.
3. Enter `127.0.0.1:41414`, check **I have an invite code**, paste the code and choose a username and password. Repeat the password and click **Connect**.
4. Compare the displayed fingerprint with the server console or `data\tls\fingerprint.txt`. Click **Trust** only if they match.
5. Check that the shared map opens and your role is **Owner**. If the server started empty, open the desired VMF and choose **Online → Send the map to the server…**. Check the filename before confirming. Sending a map to an occupied server replaces the shared map for everyone and moves the previous one to backups.

The first owner invite file disappears after registration. On later visits, leave **I have an invite code** unchecked and sign in with your username and password.

### 4. Allow teammates to connect

The setup above accepts connections only from the host. To use a LAN or private VPN, type `stop` in the server console, edit `server.toml` and restart `.\rh-server.exe`. Keep the same server folder.

| Where you connect from | Server setting in `server.toml` | Address to type in the editor |
| --- | --- | --- |
| Same computer only | `address = "127.0.0.1"` | `127.0.0.1:41414` |
| Same LAN | `address = "192.168.1.50"` | `192.168.1.50:41414` |
| Private VPN | `address = "10.8.0.5"` | `10.8.0.5:41414` |

Replace the examples with the host's actual IPv4 address. On Windows, run [`ipconfig`](https://learn.microsoft.com/en-us/windows-server/administration/windows-commands/ipconfig) and find the active Ethernet, Wi-Fi or VPN adapter. When bound to a specific LAN or VPN address, use that address on the host too.

- If you start without a configuration file, the server generates one with `address = "0.0.0.0"`, which listens on all IPv4 interfaces. Clients enter a reachable host address.
- Allow inbound **TCP 41414** for `rh-server.exe` on the host if needed. Limit the [Windows Firewall rule](https://learn.microsoft.com/en-us/windows/security/operating-system-security/network-security/windows-firewall/rules) to the intended network and teammates. If you change `port`, update the rule and the address you share.
- For friends outside your LAN, a private VPN avoids public port forwarding. Everyone must join that network and be able to reach the host.

### 5. Invite an editor or viewer

As owner, choose **Online → Server people and invites…**. Create a separate invite for each person. You can also type these commands directly in the running server console.

| Command | Effect |
| --- | --- |
| `invite editor` | Create an invite for someone who can edit the map. |
| `invite viewer` | Create a read-only invite. |
| `users` | List the accounts and pending invitations. |
| `stop` | Save the shared map and shut down the server. |

Each invitation works once and expires after seven days. Send each teammate the address, their code and the server fingerprint privately. Keep your own password and owner code to yourself.

**For teammates** — Open **Online → Connect to a server…**, enter the host address and select **I have an invite code**. Enter your code, choose your own username and password, confirm the password and click **Connect**. Check the fingerprint with the owner before choosing **Trust**. On the next visit, use your username and password.

### 6. Restart, back up or move the server

Use `stop` in the running console or press **Ctrl+C**. Wait for the process to exit. To restart later, run the same executable from the same installation.

```powershell
Set-Location -LiteralPath (Join-Path $HOME 'RustyHammerServer')
.\rh-server.exe
```

For a backup, stop the server and copy **both `server.toml` and the entire `data` folder** to a private location. The defaults are a save interval of 60 seconds, a save after 200 changes and 30 retained backups.

| Path | Contents |
| --- | --- |
| `data\map\` | Current VMF |
| `data\backups\` | Previous map versions |
| `data\users.json` | Accounts and roles |
| `data\tls\` | Server identity, including its private key and public fingerprint |
| `data\server.log` | Server events and startup messages |

Keep the server's data out of public repositories. When moving hosts, preserve the TLS folder and update the configured address to one available on the new machine.

## Troubleshooting

| Symptom | What to check |
| --- | --- |
| It works locally but a friend cannot connect | Verify the bind address, firewall and TCP port. From the teammate's PowerShell, run `Test-NetConnection 192.168.1.50 -Port 41414` with the actual host address. Look for `TcpTestSucceeded : True`. |
| The server reports an address error | Make sure the IP belongs to the host and another process isn't using the port. |
| A code fails | Check whether it is a room code or a server invite. For an existing account, sign in without an invite. Ask the owner for a new code if yours expired. |
| The fingerprint changed | Stop and verify the new fingerprint with the owner before trusting it. Check whether the server was started with a different data folder. |
| The map opens but assets are missing | Check the project's mounted folders and VPK archives. Each participant needs access to the relevant game content. |
| The editor reports a protocol mismatch | Use compatible editor and server versions. Build the server from the same release tag as the editor. |

[Back to the README](../README.md)
