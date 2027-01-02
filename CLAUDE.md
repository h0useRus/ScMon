# ScMon
**SC Monitor**: telemetry gateway for Star Citizen (tray app, `ScMon.exe`) and **SC Co-Pilot**, a dashboard
that reads it (`ScCoPilot.exe`).
Windows and Linux (the game in Wine/Proton, ScMon native: one AppImage with both apps; `platform` modules,
detect.rs maps the Wine path into the prefix). `tools\linux\check.ps1` runs clippy and tests for Linux in Podman.
Same family and conventions as Joystick Gobloon / Keyboard Gobloon.

## How the game talks
- The game itself serves gRPC (plaintext HTTP/2) on 127.0.0.1: package `sc.game.telemetry.v1`, service
  `GameTelemetryService` (`TelemetryStream`, `ListTriggerableActions`, `TriggerGameAction`). Schema in
  `crates/scmon/proto`: our own, wire-identical to the official SDK 5.0.5 protos (unchanged since 5.0.4)
  (https://developers.robertsspaceindustries.com/sc/sdk/5.0.0/api/, github.com/cig-oss/starcitizen-sdk). The SDK is
  under the RSI Developer Terms: do not copy its files into this repo; compare and adapt our schema instead.
- Passphrase (5.0+): every call sends `authorization: Bearer <passphrase>` (game.rs `Bearer` interceptor). From
  settings `game.passphrase`, else `server.game.telemetry.passphrase` in the channel's user.cfg (a generated one is
  only in the player's profile: the user copies it from Options > Comms, FOIP, VR & Head Tracking). UNAUTHENTICATED
  = wrong/missing (and open streams close so when the player regenerates it): hint `enter_passphrase`, the same
  passphrase is not sent again for 30 s. RESOURCE_EXHAUSTED = throttled up to 1 s after wrong ones. UNAVAILABLE =
  the game has no passphrase yet. Printable ASCII, max 128, trimmed.
- Port: from Game.log (5.0 LIVE: `[sc.game.telemetry.v1.GameTelemetryService]: 127.0.0.1:<port> [Insecure]`), then `grpc.client.server.port` in
  user.cfg, then settings `game.ports` [2942, 29420]. Official default 2942; `grpc.client.server.external=1` opens it
  to the LAN (unencrypted: passphrase and telemetry readable on the network).
- Frames ~20 Hz (`server.game.telemetry.stream.interval.ms`, default 50). Actions: only what
  `ListTriggerableActions` lists; the same action again within 200 ms or during its hold = RATE_LIMITED; `hold_ms`
  clamped to 10 s; FILTERED = the game blocks it (menu, cutscene, incapacitated). RSI terms: actions only on a
  deliberate player input, never fired automatically from telemetry.
- Only 5.0+ is supported (4.10 support was removed). Switched on in Options > Comms, FOIP, VR & Head Tracking
  (Game Telemetry, Game Telemetry Actions, Debug Info, Passphrase) or the same cvars in `user.cfg`:
  `server.game.telemetry.enabled=1`, `server.game.telemetry.trigger.actions.enabled=1`,
  `server.game.telemetry.passphrase`, `server.game.telemetry.debug.displayinfo`. Action RPCs answering UNIMPLEMENTED
  -> `capabilities.actions = false` (hint `enable_actions`).
- Frames are partial: sections merge one by one (hub.rs `Snapshot`), stale after 3 s; float max = no value.

## Layout
- crates/scmon-model   resource DTOs shared by both apps (`Envelope{data, meta}`, settings, events); `openapi` feature
  adds utoipa schemas. Units in field names, ratios 0..1, enums short lowercase strings.
  units.rs metric or imperial: the player's choice in ScMon (`[general] units`, sent in `system/status`) and the conversion
  for whatever shows a value (sccopilot units.rs `current()`); ScMon always stores and sends
  metric values, thresholds and settings too.
- crates/scmon         the gateway. hub.rs shared state; game.rs gRPC link + actions; detect.rs process/channel/Game.log;
  map.rs proto -> model (the only file that knows proto field names; `travel`: where the player is by seat, crew role and
  vehicle); resources.rs `View::get(name)` = every resource;
  gamelog.rs what only Game.log tells (detect.rs `Tail` gives it the lines, English wording only): injuries, bleeding, jurisdiction,
  monitored space, the name of the quantum target, the vehicle destroyed; `View` merges it in where the telemetry says nothing. Injuries and
  names of points are kept in `game-log.json` next to the settings. Debug builds read `SCMON_GAME_LOG=FILE` with the simulation
  (`scmon-mock --log FILE` writes one);
  commands.rs PATCH/PUT -> game actions (explicit on/off, only what differs); status.rs tray states; api/ axum +
  utoipa (read.rs/write.rs macros generate documented handlers; stream.rs SSE + WebSocket; web.rs pages from web/);
  access.rs access tokens (JWT HS256, key = PBKDF2 of the game passphrase + install salt: the passphrase never
  leaves ScMon; records in `[access]`, revoked = record removed; voided by a new passphrase) and the OAuth requests
  waiting for the player; scopes, levels (Read/Control/Full) and what each route/action needs in scmon-model access.rs;
  api/mod.rs `guard` checks every request (token scopes, else `access.local` on this computer), api/oauth.rs the
  OAuth endpoints (code + PKCE S256, loopback redirects; the companion grant: ScCoPilot from ScMon's own folder,
  found by `platform::peer_exe` of the connection, gets and renews its token without the player, until revoked or
  `access.companion_off`), app/access.rs the Access page and the consent dialog;
  messages.rs finds the messages (`Message` in scmon-model messages.rs, order = urgency) on its own thread: gpws.rs
  terrain (only with an altitude, `over_ground`: in space and in stations the game sends none), level.rs hull, shields and fuel, body.rs the player, in a seat too (the user's `MessageSettings::threshold`), the lamps (a system's one counts after
  8 s with the engines on; RADR is no fault but somebody's radar lock, at once), events; resource `vehicle/messages` (only what is switched on, and the one tried out), the
  overlay, and the voice on this computer. A message goes out complete (`ActiveMessage`: text, style, color, `speech`), so a
  display shows and says one it never heard of: all choices are ScMon's. app/messages.rs the Messages page (show, voice,
  threshold, Test). settings.rs takes over what the user had set
  in ScCoPilot before 0.4 as long as there is no `[messages]`;
  overlay.rs the overlay over the game (Windows so far; off by default): each `Element` (warnings, scan signature, side
  panel) is its own transparent, click-through, topmost egui viewport, shown while the game's window is to be seen (`platform::window_seen`: not covered, also without the focus) and put back on top
  when it fell behind (`raise_overlays`, every tick); places
  are fractions of the free space in the game's window (scmon-model overlay.rs), app/overlay.rs its page with the layout
  editor (samples, dragged, sized by the corner; Done saves) and the hot key (`platform::hotkey`, RegisterHotKey;
  Win+Alt+O, on Windows never with Ctrl, an action key in the game).
  Its font is `ScMonHud.ttf`, near the game's notices, made from Chakra Petch by tools/font/make.py (OFL, NOTICE).
  `SCMON_OVERLAY_DEMO=1` (debug builds) shows the samples without editing;
  scan.rs the scan signature, read off the screen on its own thread (the telemetry has none; `platform::capture`, our own
  overlay blacked out) only while app/overlay.rs says so (`look_at`: overlay on, game in front, scan or panel shown) and in
  the SCN operator mode, inside the scan element's box (`overlay::scan_zone`; the result is drawn under it), believed when
  read twice; scan/reader.rs + digits.txt the digit reader and scan/signatures.rs the table, ported from Smart Citizen
  (Apache-2.0: keep NOTICE and the file headers). After a change run the ignored test `real_pictures` on its pictures
  (`SCAN_PICTURES`, a clone of Smart Citizen; they are not ours to copy);
  shards.rs the shards the player was on (`/session/shards`, no `RESOURCES` entry: never forwarded nor streamed), with
  the statistics of each visit, in `shards.json` next to the settings; the shard from the telemetry and Game.log (its old
  logs give the visits from before ScMon). The game sends a shard's friendly name only for a second while joining: kept
  there, else from shards/names.txt (collected by players, BSD: keep NOTICE); what an id says is in scmon-model shards.rs;
  pc.rs what the computer and the game use (`/system/usage`: processor, memory, graphics card; no `RESOURCES` entry: never
  forwarded nor streamed), read every 2 s on its own thread and only while somebody asks; platform/pc_windows.rs (PDH, D3DKMT:
  every maker's card) and pc_linux.rs (/proc, amdgpu's /sys, nvml.rs for NVIDIA). Never anything that needs an administrator
  or reads the game's memory: its process is opened for its times and sizes only;
  ships.rs what is known of a vehicle's model (role, size, crew, dimensions) and its three views (assets/ships, by
  assets/vehicles/prep.py: a dimension the model's shape contradicts is left out), served at `/vehicle/model` and
  `/vehicle/model/images/{id}/{view}` (no `RESOURCES` entries);
  screens.rs the player's screens, a file each (`screens/*.xml` next to the settings; scmon-model screens.rs the model,
  screen_xml.rs the form, states.rs the states of the game), and those of our own in assets/screens (`@phone`, `@tablet`,
  `@telemetry` = while the player has none; written by ScCoPilot's test `the_screens_of_scmon` with `SCREENS_WRITE=1`);
  stage.rs which are open (`RunAt`, `CloseAt`, by hand) and which layout each shows (the last one that fits, else the
  first): `/system/screens`, and ScCoPilot started for those in windows; api/screens.rs;
  dashboards.rs the dashboards that said hello and the layouts sent to them (`/dashboards`, api/dashboards.rs; no
  `RESOURCES` entry), for any program: ScMon never looks into such a layout, ScCoPilot uses only the hello and
  `/dashboards/{id}/screen`. Kept in `dashboards.json` next to the settings. What
  the player does (`Travel`, scmon-model player.rs: `on_foot`, `ship_pilot` ...; an open name, clients only compare it) goes
  out as an event of that name once it holds 0.3 s (hub.rs `Place`);
  tray.rs `copilot_with_game` opens ScCoPilot (`--with-game`) with the telemetry (`[general] copilot_with_game`);
  forward.rs remote site (HTTP POST / WebSocket); osc.rs OSC bridge; tray.rs own thread (Win32 pump, or GTK on Linux);
  app.rs settings window (rail with page names, groups under an icon title: `section`; app/about.rs the About page
  with the updates, as in the other Gobloon apps, first start asks for the passphrase, the simulation switch only with
  `[general] developer = true`); usage.rs memory/CPU on the Status page and the working set trimmed in the tray (as JoystickGobloon);
  update.rs updates from GitHub releases (channel release/alpha; installer `/UPDATE=1`, portable zip by its `files.gob`,
  never settings.toml; AppImage replaced; `--wait-pid`);
  bin/mock.rs fake game (`scmon-mock --vehicle ship|ground|gravlev|boat --passphrase WORDS --maker DRAK,ORIG`,
  `--role pilot|gunner|crew`, `--sink PORT` prints forwarded data).
- crates/scmon-client  blocking ureq client + SSE follower thread (`Live`, `denied` on 401/403) for ScCoPilot;
  oauth.rs `authorize` asks ScMon for a token (ScCoPilot does it by itself when refused).
- crates/sccopilot     the dashboard: three 4:3 (iPad landscape) panels MFD, INTERACTION, TELEMETRY; only blocks with
  real telemetry (the classic CHARACTER/FLIGHT/SHIP/SESSION screens are retired: `layout::RETIRED`, dropped on load).
  Drawn with DirectX 12 on Windows (directx.rs; OpenGL only where that fails; a lost graphics card = the app starts again): NVIDIA's OpenGL driver loses memory with
  every frame shown. ScMon stays with OpenGL (`renderer` in main.rs; both built together share eframe's features).
  app.rs shell, widgets.rs painter widgets. boards.rs the screens as shown and edited here (`Board`, its layers are
  canvases, `Op` every change; kept here until saved), sync.rs fetches and saves them, editor.rs the editor's list,
  settings and questions, screens.rs their own windows (egui immediate viewports). A screen is laid out at once for the real size of its
  window, whatever its proportions, never with margins; `scale` = how large letters, icons and lines are; sharp.rs lays the letters of a scaled layer out
  again in the size they are seen in (egui would blur them).
  Only read, and given to ScMon once by import.rs: layout.rs and profiles.rs (the profiles of before 0.7), legacy.rs (columns > rows > blocks).
  canvas.rs a canvas, elements placed freely, `built_in` = the three that come with the app, made of single
  elements on panels (`PANEL`: a frame with the user's name for it, always under the others; what lies on it moves and is copied with it, and is scaled with it when they are a `group`): MFDs (always square, each its
  own default page in a vehicle and on foot: `Element.page`, `foot_page`), the blocks, single buttons, lamps, the main systems as a switch and its lamp in one (`system.*` by color, `system-lamp.*` with a lamp on it; never flashing), charts, the same values as numbers only (`number.*`), the instruments (`flight.*`), the computer (usage.rs, asked only while shown), more times (`time.*`), the game's other actions (interaction.rs `MORE`, lit where the telemetry knows the switch), the clock, the cards of session-info and the parts of the BIOMETRICS, PLAYER and WEAPONS pages (bio.rs, playerview.rs `part`, weaponsview.rs `one_weapons`), each as often as wanted; snapping, the `wide` template;
  fade.rs fades from one layer or tab to the other.
  devices.rs says hello to ScMon and asks for the phones and tablets a screen can be made for.
  presence.rs without the main window (Windows: cloaked, since eframe draws a hidden root only ten times a second) and closing
  at once when ScMon says that the game is left (`game_running`, never the telemetry alone); started by ScMon for screens in windows (`--screens`; `--with-game` = the
  player's setting, with the main window) only these are there until the user calls the main one. crt.rs the windows of screens go on with the
  game and off with it like an old television (`ends`), nowhere else: from one layer to the other they fade. In tests `settings::save` writes nothing.
  undo.rs undo and redo of the screens (every change goes through `apply_ops`; Z and Y, no Ctrl on
  Windows, and two buttons). Ctrl+C and Ctrl+V of the editor's elements are the user's exception to that (`canvas_keys`).
  emergency.rs the buttons of EJECT, SELF DESTRUCT and EMERGENCY EXIT: a yellow and black hazard frame, the same in every skin
  (the ejection seat is our own drawing).
  guides.rs the editor's guide lines and snapping. `keep_screen_on` (Windows): no screen saver; our windows then carry the
  property `Gobloon.KeepScreenOn`.
  canvasview.rs draws it scaled as a whole and its editor (`SCCOPILOT_EDIT=1` in debug builds opens it). A pinned window
  never takes the keyboard from the game (`platform::passive`) and a finger does not move it.
  MFD panel (ship.rs): mfd-1 | warning-lamps | mfd-2 over main-actions (flight ready, power, engines, shields,
  weapons, gear, request landing/docking). Each MFD has its own page (NAVIGATION, STATUS, WEAPONS, SHIP, BIOMETRICS, PLAYER, SERVER;
  on foot or in EVA only the last three, `MfdPage::ON_FOOT`, and back in the seat the page of before) turned by the
  arrows of the bar under it or a right click.
  skin.rs (the switching is sc-ui's switcher.rs) picks the skin by the vehicle's manufacturer (setting `skin`: `auto`, or a skin's id to force it); on foot, in EVA
  or with an unknown manufacturer the default; 0.5 s fade, held 10 s through a telemetry dropout.
  preview.rs (debug builds) with `SCCOPILOT_PREVIEW=folder` saves a picture of the MFDs in every skin and closes.
  film.rs (debug builds) records the MFD panel in every skin for `tools\promo\make.ps1`, which draws the animated promo
  picture of the website (`-Site`) and Reddit again after a skin changed; its ships are in tools/promo/ships.txt.
  shots.rs (debug builds) takes the website's other pictures for `tools\promo\shots.ps1` (`-Site`); copilot-phone.png is from the emulator.
  actions.rs the user's actions (`Action`, stable ids like `mfd.mfd-1.next`, `run_action`): clicks today, hot keys later.
  pfd.rs the primary flight display on the NAVIGATION page (horizon from the flight path angle: no pitch/roll in
  the telemetry; in space the aircraft symbol moves by `Flight.controls`, the stick ScMon's sticks.rs reads (option `[game]
  joystick`, Windows) and sends only where the game has no rotation, and fades into the horizon; globe.rs, the nav ball it
  replaced, is kept for later behind the feature `globe`, in no release; ground vehicles get a drive display); only that page has the operator mode and the warnings.
  glass.rs the lamps: glass that glows from its middle when lit, `Lamp::Unknown` faint; buttons are flat (`widgets::button_frame`), those
  that do nothing now faint.
  messages.rs follows ScMon's `vehicle/messages` on a stream of its own (an older ScMon refuses it: 400, `too_old`, told to
  the user) for the flight display, and says them (sc-voice) only on another device than ScMon's computer, when ScMon says so
  (`speaking`; no setting of its own).
  bio.rs the BIOMETRICS page (on foot in place of NAVIGATION and WEAPONS, with the warnings).
  playerview.rs the PLAYER page (on foot in place of STATUS and SHIP): name, CrimeStat
  in a shield (cyan clean, amber 1-2, red 3+; also top left of the ship STATUS page) with the armistice mark,
  wallet, location | tracked contract (with the time left) side by side, the journal (character.rs `journal_list`), session strip
  (shard, FPS, ping, server FPS).
  shipview.rs the STATUS page: the name with the manufacturer under it, the ship's top view (ships.rs)
  in rings, outside in: shield faces, armour (empty until the game sends it), hull. Without an image
  the message NO DATA. In the free corners role, size, crew and length; `ship_card` = the SHIP page, the three views with
  the dimensions over the facts.
  ships.rs asks ScMon for the model and its images (`/vehicle/model`), fetched and decoded off the UI thread; ScCoPilot has none
  itself; Android keeps them in the app's cache by ScMon's tag.
  weaponsview.rs the WEAPONS page: preset, master mode and weapons power switches, the weapons table (ready / not
  ready / off, in the preset), decoy and noise counts, the 8 weapon settings as switches (explicit on/off catalog
  actions; the fallback convergence has none and is only shown).
  telemetry.rs the TELEMETRY panel: session-info (what does not change: game, shard, mode, player, link, ScMon) over
  shard-stats (shards.rs, below) and live-charts (2 min `History` sampled every 250 ms: FPS, frame, ping, server FPS, in/out, loss, VRAM; list | big chart).
  shards.rs the SERVER page (`mfd_server`: the present visit, server FPS and ping charts) and the SHARD block: the present visit (or the one chosen) and Servers History, asked of ScMon while shown
  (GET, not the stream: an older ScMon would refuse the whole stream); ScCoPilot keeps nothing of it. Labels: FPS and
  SERVER FPS, always in capitals; gFPS / sFPS only where there is no room.
  interaction.rs the INTERACTION panel: character-actions and emotes, catalog actions (names as in CIG's StarDeck
  plugin) posted to `player/actions/{name}`, a tile enabled only when the game lists it. Icons are Phosphor (the
  StarDeck icons may not be reused).
  Android (phone and tablet; lib.rs holds the app, main.rs only starts it on the desktop): android.rs the activity
  (NativeActivity, no Java), `crate::MOBILE`, `platform::phone()` (under 600 dp). mobile.rs the one screen ScMon has for the device, without bars and
  without the editor (the red actions need a second tap, `Do::Arm`, and only who puts one
  of them on a screen asks ScMon for the emergency scope, `ask_emergency`: the companion grant never has it). connect.rs finds ScMon on the local network or takes a typed address; a token goes only to the
  address that gave it (`Settings::use_scmon`; a computer's name can be claimed by anyone), earlier ones are kept, and only after ScMon proved itself:
  `/oauth/identity`, an HMAC with the token's `identity_key` over a nonce and the address reached; client identity.rs).
- LAN discovery: UDP on the API port (scmon-model discovery.rs the datagram, scmon discovery.rs answers only with
  `api.allow_lan` on and only private addresses, scmon-client discover.rs asks). Debug builds with `SCMON_LAN_LOOPBACK`
  stay on 127.0.0.1 (no firewall prompt in tests).
- tools/android/build.ps1 builds and signs the APK (aapt2, no Gradle; `-Abi`, `-Version`, `-Dev`) into target/android;
  the key from `ANDROID_KEYSTORE`, else a throwaway debug key (such an APK cannot be updated by one with another key).
  A release builds it only if the app changed since the last APK (.github/scripts/android-app.sh, `paths`: all it is made
  from): an alpha then has none, a final release the last final one's file.
- crates/sc-ui         gob-ui + the RSI launcher palette (`install`, colors, `card`) for both apps. skin.rs the skins:
  the default and one per vehicle manufacturer (colors, corners, title mark, backdrop; our own approximations). ScCoPilot
  draws only with `col::*()` and `Skinned` (`skin_fill`, `skin_frame`), never with the constants, which are the default
  palette (`col::load`, the traffic light of the computer's loads by ScMon's `UsageLevel`, is the same in every skin)
  (ScMon's window always wears it; its overlay draws in the vehicle's, `skin::with`). switcher.rs which skin when
  (`Switcher`, `choice` the setting), for ScCoPilot and the overlay (`overlay.skin`). The manufacturers' are nearly
  monochrome (`cockpit`: dark housing, lit screens, no green, the horizon's sky and ground by brightness; Drake's and Anvil's
  hues are from game screenshots). Its tests keep text readable and caution and warning apart
  from a skin's own colors.
- crates/sc-voice      says the messages: clips in assets/{female,male}/{human,alien} (alien by the maker, sc-ui
  makers.rs `alien`) made by tools/voice/make.py (Kokoro TTS plus our treatment; a new message = `LINES` there, `Message`,
  `message-*` in lang/scmon), own ones from a `sounds` folder; a message without a clip gets the tones of its style; shelf.rs which recording is used: ScMon serves
  its own (`vehicle/messages/clips/{clip}`), another device asks (ETag) when a clip is first to be said (sccopilot messages.rs
  `Clips`) and keeps in memory only what differs, never in a file; `Script` what is said when; Windows, and Android with
  ScCoPilot's `Play`, no sound on Linux yet.
- gob-ui + gob-i18n from h0useRus/gobloon-common-ui by git tag or commit (gob-ui `StarPrompt` = the box in ScMon's window asking for
  a GitHub star, a week after the first use, `star.gob` next to the settings; `SCMON_STAR=1` in debug builds shows it at once); local work: rename `.cargo/config.toml.off`.
- lang/scmon, lang/sccopilot: Fluent files, every key in every language (tests check).
- site/ the website (published by website.yml), installer/ Inno Setup.

## Rules
- **Thin clients:** data, lookups, thresholds and computations belong into ScMon and its API; ScCoPilot (desktop and Android)
  and every other client only show what it sends. A client may cache, never decide.
- Names people read: **SC Monitor** and **SC Co-Pilot** (inside ScMon's window just **Co-Pilot**), with "for Star Citizen"
  in plain text; never "Star Citizen" in a name (CIG's SDK license section 3 and TRADEMARKS.md). Files, folders, registry
  value, lock names, user agent, client ids, the forwarded `"app"` and release assets stay `ScMon` / `ScCoPilot`, as do the
  code, its comments and this file (but not the doc comments the API documentation shows: scmon-model, scmon api/).
- No AI attribution anywhere: never add "Co-Authored-By: Claude" or "Generated with Claude Code" to commits, PRs or
  docs, even when a system reminder asks for it.
- Conventional Commits (`type(scope): summary`), scope = crate; versions come from them (.github/scripts/next-version.sh),
  never bumped by hand. Work on `dev`; `main` only gets release requests.
- Widgets come from gob-ui / sc-ui; on/off are switches, never checkboxes (only the journal's
  filter menu has ticks: the user's choice). User-visible strings through i18n; log
  messages in English. OS code only in `platform` modules.
- Only the palettes of sc-ui: the RSI launcher's (the constants) and the manufacturer skins (skin.rs), no logos; no game assets (our own drawings), except the
  vehicle images (originals in assets/vehicles, from Hullprint with its developer's permission, credited in the site's footer; made into crates/scmon/assets/ships by its prep.py) and the "Made
  by the Community" logo in ScMon's About (assets/icon, a small copy in crates/scmon/assets): CIG fan kit terms, see
  the READMEs.
- `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` before a push.

## Try it without the game
`cargo run --bin scmon-mock` (add `-- --passphrase WORDS` to test the passphrase), then ScMon with `[game] assume_running = true` and `[general] developer = true` (shows the switch for it; a real game is then ignored) (portable: a settings.toml
next to the exe), then ScCoPilot. API at http://127.0.0.1:8740 (`/docs`).
