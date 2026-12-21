language-name = English

tray-settings = Settings
tray-dashboard = Dashboard
tray-docs = API explorer
tray-copilot = Open ScCoPilot
tray-pause = Pause forwarding
tray-quit = Quit

state-gray = Game not running
state-blue = Game running, no telemetry
state-green = Telemetry connected
state-red = Error

nav-status = Status
nav-game = Game
nav-api = Local API
nav-forwarding = Forwarding
nav-osc = OSC bridge
nav-general = General

status-client = Game client
status-channel = Channel
status-version = Version
status-port = Telemetry port
status-caps = Capabilities
caps-control = Read and control
caps-read = Read only (game actions off)
status-rate = Frame rate
status-frames = Frames received
status-open = Open

hint-enable-user-cfg = Telemetry is off. Add server.game.telemetry.enabled=1 to user.cfg of this channel and restart the game.
hint-spawn-character = Waiting for telemetry: the game starts it once your character has spawned.
hint-enable-actions = Game actions are off. Add server.game.telemetry.trigger.actions.enabled=1 to user.cfg.
hint-enter-passphrase = The game refused the telemetry passphrase. Copy it from Options > Comms, FOIP, VR & Head Tracking > Game Telemetry Passphrase and paste it on the Game page.
fix-user-cfg = Add the lines to user.cfg
fix-passphrase = Enter the passphrase
msg-cfg-set = user.cfg updated. Restart the game.
msg-saved = Saved
msg-unknown-resource = Unknown resource

game-title = Game client
game-channel = Follow client
channel-auto = Auto (the running one)
game-port-from-log = Read the telemetry port from Game.log
game-passphrase = Telemetry passphrase
game-passphrase-show = Show the passphrase
game-passphrase-hide = Hide the passphrase
game-passphrase-help = Copy it in the game from Options > Comms, FOIP, VR & Head Tracking > Game Telemetry Passphrase. Empty: the one in user.cfg (server.game.telemetry.passphrase). It travels unencrypted, so keep Local Services Access on Local Only.
game-ports = Ports to try
game-ports-help = Used when Game.log names no port. Known: 2942, 29420.
game-assume = Assume the game is running
game-assume-help = For development with scmon-mock: connect without a StarCitizen.exe process.
game-enable = Enable telemetry
game-enable-help = Turn it on in the game: Options > Comms, FOIP, VR & Head Tracking > Game Telemetry (and Game Telemetry Actions for commands). Or add the lines to user.cfg of the running channel.

api-title = Local API
api-port = Port
api-lan = Allow access from the local network
api-lan-help = Tablets and phones can connect. Requests from other computers need the token.
api-token = Token
api-generate = Generate a token
api-rate = Stream rate limit

fwd-title = Forward to a remote site
fwd-enabled = Send telemetry to a remote site
fwd-mode = Mode
fwd-url = URL
fwd-interval = Interval
fwd-token = Bearer token
fwd-headers = Extra headers
fwd-resources = Resources (empty: all)
fwd-only-connected = Only while telemetry flows
fwd-sent = Sent
fwd-failed = Failed
fwd-connected = connected

osc-title = OSC bridge
osc-help = For hosts without HTTP, such as Joystick Gobloon's Lua scripts or Bitfocus Companion. Values go out as OSC messages; commands come in on the listening port.
osc-enabled = Enable OSC
osc-target = Send to
osc-rate = Rate
osc-listen = Listen on port
osc-mappings = Values sent
osc-path = Resource/field
osc-address = OSC address
osc-add = Add value
osc-received = Received

general-title = General
general-autostart = Start with Windows (in the tray)
general-language = Language
language-system = System
general-log = Log
log-all = Everything
log-important = Important
log-critical = Errors only
general-open-log = Open the log

about-title = About
about-text = ScMon is free, with no ads and no tracking. A donation helps pay for the time that goes into every release.
about-support = Support ScMon
about-support-tip = Donate with PayPal

button-save = Save
button-cancel = Cancel
