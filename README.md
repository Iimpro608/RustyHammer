<p align="center">
  <img src="assets/brand/emblem.png" width="132" alt="Rusty Hammer emblem">
</p>

<h1 align="center">Rusty Hammer</h1>

<p align="center">
  A Source 1 VMF editor for Windows, built with Rust and Bevy.<br>
  <strong><a href="https://github.com/Iimpro608/RustyHammer/releases/latest/download/RustyHammer-Windows-x64.zip">Download for Windows x64</a></strong>
  · <a href="#getting-started">Getting started</a>
  · <a href="#game-support">Game support</a>
  · <a href="docs/HOSTING.md">Host a server</a>
  · <a href="docs/ASSISTANT_MCP.md">MCP guide</a>
  · <a href="#building-from-source">Build from source</a>
</p>

Edit maps for **Garry's Mod, Team Fortress 2, Counter-Strike: Source, Half-Life 2, Half-Life 2: Deathmatch and Portal 2**. Built-in map compilation and game launch are currently available **only for Garry's Mod**.

![The model catalogue next to a live 3D map view](docs/img/catalog.png)

## Why Rusty Hammer?

Rusty Hammer grew out of building large Garry's Mod maps. A first project might be a house on a hillside. A roleplay server might need a whole district with working doors, streetlights, tunnels and interiors. The editor lets you work on both using the same VMF files.

**For new mappers**, the simple interface uses everyday names, measurements in metres and guided lessons. Build a room, place a door and see how the light changes as you move through it. Lessons check what you built.

**For experienced mappers and server teams**, the full interface exposes 2D views, layers, entity properties, inputs and outputs. Open an existing VMF, edit one part of the map and keep working with your Source tools. The editor preserves untouched VMF text, including fields it does not understand.

## Game support

| Game | Open, edit and save VMF | Compile and launch from Rusty Hammer |
| --- | --- | --- |
| Garry's Mod | Yes | Yes, with the game and its tools installed |
| Team Fortress 2 (TF2) | Tested on [jump_lotus](https://github.com/malecus/TF2Maps/blob/0614c4f237bd66a775cb4a115e23a1e6966ac4ba/jump_lotus/map/jump_lotus.vmf) | Use TF2 tools |
| Counter-Strike: Source (CS:S) | Tested on [xb_minigolf_stage_test1](https://github.com/patrickmoc/Xbmann-Source-Maps/blob/06b58c5cee97f1883ba9dc37fcf38b6b931640f1/CSS/surf_minigolf/xb_minigolf_stage_test1.vmf) | Use CS:S tools |
| Half-Life 2 | Tested on [WaterPit](https://github.com/WeGlove/HL2Maps/blob/cb846d17a1d177113a3081fce6f1bab0af073c26/WaterPit/WaterPit.vmf) | Use Half-Life 2 tools |
| Half-Life 2: Deathmatch | Tested on [dchaos_dev](https://github.com/dad98253/hl2dm_maps/blob/c443d54a03f4d15b0c64551b85c07e5baa727d2b/dchaos_dev.vmf) | Use HL2:DM tools |
| Portal 2 | Tested on [imanex_challenge_paintgun](https://github.com/StefanH-AT/portal2-workshop-vmf/blob/90bff5f2deaed10ccbd0d3595f89b429f2b096de/imanex_challenge_paintgun.vmf) | Use Portal 2 tools |

For each of the five linked maps, we moved one object, saved a copy and reopened it in v0.9.2. Undoing the edit and saving restored the original file byte for byte. Moving an object can round its coordinates to two decimal places, including axes you left unchanged.

These checks cover VMF editing. We didn't test every game-specific entity, material, model or gameplay mechanic. Mount the content folders or VPK archives you need in your project. For games other than Garry's Mod, save the VMF and compile and test it with the target game's own tools.

## Getting started

1. Download **[RustyHammer-Windows-x64.zip](https://github.com/Iimpro608/RustyHammer/releases/latest/download/RustyHammer-Windows-x64.zip)** from [Releases](https://github.com/Iimpro608/RustyHammer/releases/latest).
2. Extract the entire ZIP to a writable folder. Keep `RustyHammer.exe`, `current.txt` and the `versions` folder together.
3. Run **RustyHammer.exe**. The standard build requires no activation key or Rusty Hammer account. For English, use **Settings → General → Language** (in Russian, **Настройки → Общее → Язык / Language**).
4. Choose **New map** to try a lesson or **Open map** to load a `.vmf`. Use a copy when trying an existing project for the first time.
5. For a **Garry's Mod** project, install the game through Steam and check the game path. Try a draft build before a full lighting build. For other games, follow the [game support table](#game-support).

The ZIP includes the editor and its local MCP bridge. Game content, Workshop packs and external compilers come from your own installation. A compiled `.bsp` is the playable output. Keep the original `.vmf` for editing.

<p align="center">
  <img src="docs/img/lesson.png" width="49%" alt="A lesson highlighting the next tool">
  <img src="docs/img/house.png" width="49%" alt="The finished house in the map">
</p>

## What you can do

| Task | Tools |
| --- | --- |
| Block out a level | Draw rooms, stairs, roofs, arches and fences. Cut, merge and reshape blocks in 3D or orthographic views. |
| Sculpt terrain | Raise and smooth ground, paint by slope, blend textures, lay paths and add water. |
| Dress a scene | Search mounted models, scatter props, plant forests and place custom materials. |
| Make things work | Connect buttons, doors and triggers. Inspect entity properties and trace inputs and outputs. |
| Preview lighting | Switch between even light, a live game-style preview and baked lighting. Adjust lamps, sky, fog and ambience. |
| Work on large maps | Spatial chunks separate floors. Visibility checks skip static model parts hidden behind solid surfaces. Repeated models share geometry and materials. |
| Work together | Host a temporary room or run a persistent editing server. See other editors and their changes in the map. |
| Build and diagnose | Run draft or full Garry's Mod builds, pack custom content, inspect map budgets and investigate compiler errors. |

## Edit together

**For a quick session**, open a map and choose **Online → A room on my computer… → Open the room**. Share the address and room code with your teammates. They choose **Online → Join a friend’s room…**. Keep the host editor open.

**For a persistent map**, run `rh-server` on your computer. It saves the map and keeps it available while your editor is closed. Each teammate joins through **Online → Connect to a server…** with an individual invite. The v0.9.2 editor ZIP includes the room feature. The standalone server is built separately.

**[Host a server and connect to it](docs/HOSTING.md)** covers building the server, loading your VMF, signing in as owner, inviting teammates over a LAN or VPN, backups and troubleshooting.

## Connect an MCP client

Rusty Hammer includes **wfedit-mcp.exe**, a local Model Context Protocol bridge. A compatible client can inspect the open map, request a rendered view and edit a selection while you watch. You can group edits into one undo step. Access is off by default.

Open **Settings → General**, enable **Let an assistant work with the map** and choose **Copy the assistant setup**. Paste the configuration into your MCP client. Start with a read-only task such as *“Inspect the selected doorway, show it from both sides and report any overlapping geometry.”*

See the [MCP guide](docs/ASSISTANT_MCP.md) for connection details, example workflows and undo. The [Blender helper](scripts/blender/rh_io.py) can import a region and export a model.

## Building from source

Use Windows x64, Git, current stable Rust with the MSVC toolchain, Visual Studio C++ Build Tools and a Windows SDK. Run these commands in PowerShell.

```powershell
git clone https://github.com/Iimpro608/RustyHammer.git
Set-Location RustyHammer
cargo build --locked --release --bins -p rusty-hammer
.\target\release\rusty-hammer.exe
```

Keep `wfedit-mcp.exe` alongside the editor for MCP access. The default Cargo features build the standard edition. To run the visibility tests, use `cargo test --locked --release --bin rusty-hammer -- visibility::`.

## Feedback and contributions

[Report a bug](https://github.com/Iimpro608/RustyHammer/issues/new) with the editor version, steps to reproduce and what you expected. For rendering issues, include the GPU, lighting mode and a screenshot. A small VMF that you can share helps reproduce map-specific problems. Remove private paths, server details and personal data before posting.

## License

Rusty Hammer is available under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option. Third-party components retain their own licenses. See [third-party notices](assets/app/THIRD_PARTY.txt), [Fira Sans](assets/FiraSans-License.txt) and [Hack](assets/fonts/Hack-License.txt).

Made by IOBI.
