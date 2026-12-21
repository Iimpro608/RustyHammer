<p align="center">
  <img src="assets/brand/emblem.png" width="132" alt="Rusty Hammer emblem">
</p>

<h1 align="center">Rusty Hammer</h1>

<p align="center">
  A Windows map editor for Garry's Mod and Source, built with Rust and Bevy.<br>
  <strong><a href="https://github.com/Iimpro608/RustyHammer/releases/latest/download/RustyHammer-Windows-x64.zip">Download for Windows x64</a></strong>
  · <a href="#getting-started">Getting started</a>
  · <a href="docs/ASSISTANT_MCP.md">MCP guide</a>
  · <a href="#building-from-source">Build from source</a>
</p>

![The model catalogue next to a live 3D map view](docs/img/catalog.png)

## Why Rusty Hammer?

Rusty Hammer grew out of building large Garry's Mod maps. A first project might be a house on a hillside. A roleplay server might need a whole district with working doors, streetlights, tunnels and interiors. The editor lets you work on both using the same VMF files.

**For new mappers**, the simple interface uses everyday names, measurements in metres and guided lessons. Build a room, place a door and see how the light changes as you move through it. Lessons check what you built.

**For experienced mappers and server teams**, the full interface exposes 2D views, layers, entity properties, inputs and outputs. Open an existing VMF, edit one part of the map and keep working with your Source tools. The editor preserves untouched VMF text, including fields it does not understand.

## Getting started

1. Download **[RustyHammer-Windows-x64.zip](https://github.com/Iimpro608/RustyHammer/releases/latest/download/RustyHammer-Windows-x64.zip)** from [Releases](https://github.com/Iimpro608/RustyHammer/releases/latest).
2. Extract the entire ZIP to a writable folder. Keep `RustyHammer.exe`, `current.txt` and the `versions` folder together.
3. Run **RustyHammer.exe**. The standard build requires no activation key or Rusty Hammer account. For English, use **Settings → General → Language** (in Russian, **Настройки → Общее → Язык / Language**).
4. Choose **New map** to try a lesson or **Open map** to load a `.vmf`. Use a copy when trying an existing project for the first time.
5. Install Garry's Mod through Steam for its models, materials and map compilers. Check the game path and mounted content if an asset is missing. Use a draft build to test the layout before a full lighting build.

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
| Work together | Host or join a collaborative editing session. See other editors and their changes in the map. |
| Build and diagnose | Run draft or full builds, pack custom content, inspect map budgets and investigate compiler errors. |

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
