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
caps-read = Read only (4.10)
status-rate = Frame rate
status-frames = Frames received
status-open = Open

hint-set-env-var = Telemetry is off in this client. Set GRPC_CLIENT_SERVER_ENABLED=true for your user and restart the RSI Launcher.
hint-enable-user-cfg = Telemetry is off. Add server.game.telemetry.enabled=1 to user.cfg of this channel and restart the game.
hint-spawn-character = Waiting for telemetry: the game starts it once your character has spawned.
hint-enable-actions = Game actions are off. Add server.game.telemetry.trigger.actions.enabled=1 to user.cfg.
fix-env-var = Set GRPC_CLIENT_SERVER_ENABLED
fix-user-cfg = Add the lines to user.cfg
msg-env-set = Variable set. Restart the RSI Launcher and the game.
msg-cfg-set = user.cfg updated. Restart the game.
msg-saved = Saved
msg-unknown-resource = Unknown resource

game-title = Game client
game-channel = Follow client
channel-auto = Auto (the running one)
game-port-from-log = Read the telemetry port from Game.log
game-ports = Ports to try
game-ports-help = Used when Game.log names no port. Known: 2942, 29420.
game-assume = Assume the game is running
game-assume-help = For development with scmon-mock: connect without a StarCitizen.exe process.
game-enable = Enable telemetry (4.10 LIVE)
game-enable-help = 4.10 turns telemetry on with a user environment variable that the RSI Launcher passes to the game. 5.x uses user.cfg instead.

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
