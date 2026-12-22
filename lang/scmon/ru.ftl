language-name = Русский

tray-settings = Настройки
tray-dashboard = Дашборд
tray-docs = Обзор API
tray-copilot = Открыть ScCoPilot
tray-pause = Приостановить отправку
tray-quit = Выход

state-gray = Игра не запущена
state-blue = Игра запущена, нет телеметрии
state-green = Телеметрия подключена
state-red = Ошибка

nav-status = Состояние
nav-game = Игра
nav-api = Локальный API
nav-forwarding = Отправка
nav-osc = OSC-мост
nav-general = Общие
nav-expand = Показать названия страниц
nav-collapse = Скрыть названия страниц
status-usage = ScMon использует
first-pass-title = Пароль телеметрии
first-pass-intro = Star Citizen 5.0 отдаёт телеметрию только программам, которые знают созданный для вас пароль.
first-pass-step-1 = В игре откройте Options > Comms, FOIP, VR & Head Tracking.
first-pass-step-2 = Включите Game Telemetry (и Game Telemetry Actions для команд).
first-pass-step-3 = Скопируйте Game Telemetry Passphrase и вставьте сюда.
first-pass-cfg = Его можно изменить позже на странице «Игра». Уже задан в user.cfg (server.game.telemetry.passphrase)? Тогда выберите «Позже».
first-pass-later = Позже

status-client = Клиент игры
status-channel = Канал
status-version = Версия
status-port = Порт телеметрии
status-caps = Возможности
caps-control = Чтение и управление
caps-read = Только чтение (действия в игре выключены)
status-rate = Частота кадров
status-frames = Получено кадров
status-open = Открыть

hint-enable-user-cfg = Телеметрия выключена. Добавьте server.game.telemetry.enabled=1 в user.cfg этого канала и перезапустите игру.
hint-spawn-character = Ждём телеметрию: игра включает её после появления персонажа.
hint-enable-actions = Действия в игре выключены. Добавьте server.game.telemetry.trigger.actions.enabled=1 в user.cfg.
hint-enter-passphrase = Игра не приняла пароль телеметрии. Скопируйте его в игре: Options > Comms, FOIP, VR & Head Tracking > Game Telemetry Passphrase — и вставьте на странице «Игра».
fix-user-cfg = Добавить строки в user.cfg
fix-passphrase = Ввести пароль
msg-cfg-set = user.cfg обновлён. Перезапустите игру.
msg-saved = Сохранено
msg-unknown-resource = Неизвестный ресурс

game-title = Клиент игры
game-channel = Какой клиент
channel-auto = Авто (запущенный)
game-port-from-log = Брать порт телеметрии из Game.log
game-passphrase = Пароль телеметрии
game-passphrase-show = Показать пароль
game-passphrase-hide = Скрыть пароль
game-passphrase-help = Скопируйте его в игре: Options > Comms, FOIP, VR & Head Tracking > Game Telemetry Passphrase. Пусто — берётся из user.cfg (server.game.telemetry.passphrase). Передаётся без шифрования, поэтому оставьте Local Services Access в режиме Local Only.
game-ports = Порты для попыток
game-ports-help = Если в Game.log порта нет. Известные: 2942, 29420.
game-assume = Считать, что игра запущена
game-assume-help = Для разработки со scmon-mock: подключаться без процесса StarCitizen.exe.
game-enable = Включить телеметрию
game-enable-help = Включается в игре: Options > Comms, FOIP, VR & Head Tracking > Game Telemetry (для команд — ещё Game Telemetry Actions). Или добавьте строки в user.cfg запущенного канала.

api-title = Локальный API
api-port = Порт
api-lan = Разрешить доступ из локальной сети
api-lan-help = Подключаться смогут планшеты и телефоны. Запросам с других компьютеров нужен токен.
api-token = Токен
api-generate = Сгенерировать токен
api-rate = Предел частоты потоков

fwd-title = Отправка на сторонний сайт
fwd-enabled = Отправлять телеметрию на сайт
fwd-mode = Режим
fwd-url = Адрес
fwd-interval = Интервал
fwd-token = Bearer-токен
fwd-headers = Доп. заголовки
fwd-resources = Ресурсы (пусто: все)
fwd-only-connected = Только пока идёт телеметрия
fwd-sent = Отправлено
fwd-failed = Ошибок
fwd-connected = подключено

osc-title = OSC-мост
osc-help = Для программ без HTTP, например Lua-скриптов Joystick Gobloon или Bitfocus Companion. Значения уходят OSC-сообщениями, команды принимаются на порту прослушивания.
osc-enabled = Включить OSC
osc-target = Куда отправлять
osc-rate = Частота
osc-listen = Слушать порт
osc-mappings = Отправляемые значения
osc-path = Ресурс/поле
osc-address = OSC-адрес
osc-add = Добавить значение
osc-received = Принято

general-title = Общие
general-autostart = Запускать при входе в систему (в трее)
general-language = Язык
language-system = Системный
general-log = Журнал
log-all = Всё
log-important = Важное
log-critical = Только ошибки
general-open-log = Открыть журнал

update-title = Обновления
update-on-start = Проверять новую версию при запуске и устанавливать её
update-channel = Обновлять до
update-channel-release = Только релизы
update-channel-release-tip = Только финальные релизы, проверенные лучше всего.
update-channel-alpha = Также альфа-сборки
update-channel-alpha-tip = Самая новая сборка: альфа-сборки с последними изменениями сразу после выхода, и финальные релизы.
update-check = Проверить обновления
update-checking = Ищем новую версию…
update-latest = У вас последняя версия
update-available = Доступна версия { $version }
update-install = Обновить сейчас
update-downloading = Загружаем версию { $version }…
update-error = Не удалось проверить обновления
update-debug = Отладочные сборки не обновляются сами
update-install-error = Не удалось установить обновление: { $error }

about-title = О программе
about-text = ScMon бесплатен, без рекламы и слежки. Пожертвование помогает оплатить время, которое уходит на каждый выпуск.
about-support = Поддержать ScMon
about-support-tip = Пожертвовать через PayPal
about-source = Исходный код
about-bug = Сообщить об ошибке
about-bug-tip = Открывает новую задачу на GitHub с уже указанной версией
about-community-tip = Сделано сообществом Star Citizen: фанатский проект, не созданный Cloud Imperium Games

button-save = Сохранить
button-cancel = Отмена
