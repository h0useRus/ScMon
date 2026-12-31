<p align="center">
  <img src="assets/icon/emblem.png" width="120" alt="SC Monitor emblem">
</p>

<h1 align="center">SC Monitor</h1>

<p align="center">
  <b>For Star Citizen: its telemetry as a local REST API — for Stream Deck, scripts, cockpits and your own dashboards.</b>
</p>

<p align="center">
  <a href="https://github.com/h0useRus/ScMon/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/h0useRus/ScMon?label=release"></a>
  <a href="https://github.com/h0useRus/ScMon/actions/workflows/ci.yml"><img alt="CI" src="https://img.shields.io/github/actions/workflow/status/h0useRus/ScMon/ci.yml?branch=dev&label=CI"></a>
  <img alt="Windows 10 / 11" src="https://img.shields.io/badge/Windows-10%20%7C%2011-0078D4">
  <img alt="Linux" src="https://img.shields.io/badge/Linux-AppImage-FCC624">
  <img alt="OpenAPI 3.1" src="https://img.shields.io/badge/OpenAPI-3.1-4FA3E0">
  <a href="LICENSE"><img alt="MIT license" src="https://img.shields.io/badge/license-MIT-green"></a>
  <a href="https://www.paypal.com/paypalme/h0userus"><img alt="Donate" src="https://img.shields.io/badge/donate-PayPal-00457C?logo=paypal&logoColor=white"></a>
</p>

<p align="center">
  <a href="https://h0userus.github.io/scmon-site/"><b>Website</b></a> ·
  <a href="https://github.com/h0useRus/ScMon/releases/latest"><b>Download</b></a> ·
  <a href="https://h0userus.github.io/scmon-site/start.html"><b>Getting started</b></a> ·
  <a href="https://h0userus.github.io/scmon-site/api.html"><b>API</b></a> ·
  <a href="https://h0userus.github.io/scmon-site/integrations.html"><b>Integrations</b></a> ·
  <a href="https://www.paypal.com/paypalme/h0userus"><b>Donate</b></a>
</p>

<p align="center">
  <img src="site/img/copilot-mfd.png" width="860" alt="SC Co-Pilot, MFD panel in atmospheric flight: primary flight display with the horizon and a terrain warning, the warning lamps, the ship's shield faces, the main actions">
</p>

---

Star Citizen runs a small telemetry service on your PC: your character's vitals, your ship's flight data, power,
shields, annunciators, quantum drive and more, about 18 times a second. **SC Monitor** (`ScMon.exe`) connects to it, follows
whichever client you start (LIVE, PTU, EPTU, Tech-Preview), and serves everything as a clean, documented,
resource-based API on `http://127.0.0.1:8740`. From 5.0 on, the same API also **sends commands to the game**:
lights, landing gear, power, IFCS assists, quantum drive.

**SC Co-Pilot** (`ScCoPilot.exe`) comes with it: a second-screen dashboard in the game's colors that shows it all.

## Features

- **Resource API built around the game**: `/player/vitals`, `/wallet`, `/vehicle/flight`, `/vehicle/power`,
  `/vehicle/shields`, `/vehicle/warnings`, `/contracts/tracked`, `/session`... Every answer is `{data, meta}`;
  units are in the field names (`speed_mps`, `altitude_m`), fractions are `0..1`.
- **Streaming**: every resource streams as Server-Sent Events (`/vehicle/flight/stream`), several at once on
  `/stream?resources=…`, or both ways over a **WebSocket** (`/ws`: subscribe, get, change, invoke).
- **Control (game 5.x)**: `PUT /vehicle/lights {"on": true}` — SC Monitor compares with the telemetry and sends only the
  game actions that make a difference. Dangerous ones (eject, power off) need `"confirm": true`.
- **OpenAPI 3.1 + API explorer**: try every endpoint at `/docs`, a live dashboard at `/`, the schema at
  `/openapi.json` — all in the RSI launcher's colors.
- **Tray icon with four states**: gray — game not running, blue — no telemetry, green — connected, red — error.
- **Finds the game by itself**: the running client, its version and build, the telemetry port from `Game.log`, and
  tells you how to switch telemetry on (one click sets it up).
- **Access tokens with scopes**: choose what programs on this computer get without a token (everything, read
  only, nothing); tools ask for a token by OAuth and you approve them in SC Monitor, with levels (Read / Control / Full)
  and per-scope switches. Tokens are signed with a key made from your game passphrase, which never leaves SC Monitor.
- **Forward to a website**: JSON batches by HTTP POST or a WebSocket stream to your own server, with a token,
  extra headers and a resource filter.
- **OSC bridge**: values out to [Joystick Gobloon](https://github.com/h0useRus/JoystickGobloon) (its Lua scripts
  read them as an OSC device) or Bitfocus Companion, commands in from any OSC button.
- **Messages, shown and spoken**: terrain, pull up, missile, hits, hull, shields and fuel low or critical, faults of the
  ship's systems, your health, hydration, nutrition, radiation and air, quantum travel, contracts, on an overlay in the game (Windows) and in SC Co-Pilot. Switch each one on or off, set where it begins, and have a female or male
  ship's computer say it.
- **Scan results** on the overlay (Windows): SC Monitor reads the signature at the scanner's ping off the screen and names the
  mineral, gems or salvage and how many; a side panel keeps the last results.
- **SC Co-Pilot dashboard**, three panels in the iPad's 4:3 for a second screen or a tablet:
  - **MFD**: two multi-function displays with the warning lamps between them and the main actions below (flight
    ready, power, engines, shields, weapons, gear, request landing / docking). Each MFD turns its pages with the
    arrows: NAVIGATION (a primary flight display; a drive display in ground vehicles), STATUS
    (the ship from above in its shield faces and hull), WEAPONS (preset, master mode, the weapons, decoys and
    noise, the weapon settings as switches), SHIP (three views with the dimensions, role, size and crew),
    BIOMETRICS (health, pulse, air, radiation), PLAYER (CrimeStat, wallet, location, contract, journal) and SERVER
    (the shard and the statistics of your visit). On foot there are only the last three.
  - **TELEMETRY**: the session at a glance and live charts of FPS, frame time, ping, server FPS, bandwidth, packet
    loss and VRAM over the last two minutes.
  - **INTERACTION**: mobiGlas, inventory, helmet, visor wipe, flashlight, starmap and every emote, one tap each.

  Lay the panels out yourself (drag blocks, resize, hide, add screens) and open any of them in its own window.
  On a canvas, a screen for a display of any shape, you place single elements freely: MFDs, ship buttons, warning lamps,
  weapon settings, charts, the clock, the session, the biometrics and the player's data one by one, with guide lines that
  help to align them.
  Tick for each screen when it is shown: on foot, as pilot, gunner or crew of a ship, as driver, gunner or crew of a ground
  vehicle. On Windows it can keep the screen saver off.

  Keep several layouts as **profiles**, each in a file of its own, and send them to your phone, tablet or another computer,
  designed on the PC in the size of that screen. SC Monitor tells every screen when to change. SC Co-Pilot can open by
  itself with the game, without its main window or with only the screens you chose for that, and close when
  you leave the game. Its screens go on and off with the game like an old television.

<p align="center">
  <img src="site/img/copilot-onfoot.png" width="860" alt="SC Co-Pilot on foot: biometrics and the player page with CrimeStat, wallet, location, contract and journal">
</p>

## Quick start

1. Download `ScMon-<version>-setup.exe` (or the portable zip) from the
   [latest release](https://github.com/h0useRus/ScMon/releases/latest) and run it. On Linux (the game in Wine,
   Proton or Lutris) take `ScMon-<version>-x86_64.AppImage`, make it executable and start it. SC Monitor updates itself
   (About page: final releases only, or alpha builds too). SC Co-Pilot for an Android phone or tablet:
   [how to install it](https://h0userus.github.io/scmon-site/android.html).
2. Switch telemetry on in the game (Star Citizen 5.0 or later): **Options > Comms, FOIP, VR & Head Tracking**, set
   **Game Telemetry** (and **Game Telemetry Actions** for commands) to **Yes**, click **Game Telemetry Passphrase** to
   copy the passphrase and paste it into SC Monitor's **Game** page. Or in `StarCitizen\<channel>\user.cfg` (SC Monitor reads
   the passphrase from there too):
   ```ini
   server.game.telemetry.enabled=1
   server.game.telemetry.trigger.actions.enabled=1
   server.game.telemetry.passphrase=your-own-words
   ```
3. Start the game and spawn your character: the tray icon turns green.
4. Open `http://127.0.0.1:8740/docs`, or start **SC Co-Pilot**.

```sh
curl http://127.0.0.1:8740/api/v1/player/vitals
curl "http://127.0.0.1:8740/api/v1/values?paths=vehicle/shields/level_ratio,wallet/balance_auec"
curl -N "http://127.0.0.1:8740/api/v1/vehicle/flight/stream?rate_hz=5&changes_only=true"
curl -X PUT http://127.0.0.1:8740/api/v1/vehicle/lights -H "Content-Type: application/json" -d '{"on": true}'
```

> **Status:** early. The game's telemetry service is itself new and changes between builds: RSI gives no
> backward compatibility guarantee between game releases. Bugs and ideas are welcome in
> [issues](https://github.com/h0useRus/ScMon/issues).

## Building from source

Rust is pinned in [`rust-toolchain.toml`](rust-toolchain.toml). No game needed: `scmon-mock` plays a fake one.

```sh
cargo run --bin scmon-mock                     # fake game (--passphrase WORDS like the real one)
cargo run --bin ScMon                          # with [game] assume_running = true, [general] developer = true
cargo run --bin ScCoPilot
cargo test --workspace
```

Translations are [Fluent](https://projectfluent.org/) files in [`lang/`](lang).

## Credits

The telemetry protocol is documented in RSI's
[Star Citizen SDK](https://developers.robertsspaceindustries.com/sc/sdk/5.0.0/telemetry/); it was first described by
the community projects [verse-data-gateway](https://github.com/zolij/verse-data-gateway) and
[sc-telemetry-deck](https://github.com/Sokren/sc-telemetry-deck). The UI is built on
[gobloon-common-ui](https://github.com/h0useRus/gobloon-common-ui) and [egui](https://github.com/emilk/egui).

The scan signatures are read with the table and the digit reader of Smart Citizen (Copyright 2026 Osiris DevWorks,
LLC, Apache License 2.0), ported to Rust: see [NOTICE](NOTICE).

The ship holograms are made from the pictures of [Hullprint](https://github.com/voidput/hullprint) by
[SC ORG LABS](https://github.com/voidput).

The overlay's fonts are ScMon HUD, made from Chakra Petch (`tools/font/make.py`), and Exo 2, both under the SIL Open Font
License 1.1 (see [NOTICE](NOTICE)).

<a href="https://www.robertsspaceindustries.com/enlist?referral=STAR-YHV2-4J7R"><img src="site/img/made-by-the-community.png" width="96" alt="Made by the Community"></a>

New to Star Citizen? [Enlist with the author's referral link](https://www.robertsspaceindustries.com/enlist?referral=STAR-YHV2-4J7R).

SC Monitor is a fan project, not affiliated with Cloud Imperium Games or Roberts Space Industries. Star Citizen® is
a registered trademark of Cloud Imperium Rights LLC. The "Made by the Community" logo is CIG's, from the
[RSI fan kit](https://robertsspaceindustries.com/fankit).

## Support

SC Monitor is free, with no ads and no tracking. If it made your cockpit better, a
[donation](https://www.paypal.com/paypalme/h0userus) helps pay for the time that goes into every release.

## License

[MIT](LICENSE); the scan reader is under the Apache License 2.0 ([NOTICE](NOTICE)).
