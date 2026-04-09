# ==============================================================================
#  Makefile для Rust Multithreaded Web Server
#  Использование: make <target>
#  Запусти сервер в одном терминале (make run), curl в другом
# ==============================================================================

ADDR     := http://127.0.0.1:7878
CURL     := curl -s
CURL_V   := curl -sv          # verbose: заголовки запроса и ответа
CURL_T   := curl -s -w "\n⏱  время: %{time_total}s  |  статус: %{http_code}\n"

.PHONY: all run build watch \
        get echo slow slow2 slow-parallel status status-watch crash not-found \
        flood flood-slow headers methods timing parallel \
        demo-full demo-queue help

# ── Запуск и сборка ────────────────────────────────────────────────────────────

## Скомпилировать и запустить сервер
run:
	cargo run

## Только скомпилировать (проверить ошибки)
build:
	cargo build

# ── Базовые запросы ────────────────────────────────────────────────────────────

## GET / — главная страница (HTML)
get:
	@echo "━━━  GET /  ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━"
	$(CURL_T) $(ADDR)/

## GET /echo — простой ping-pong
echo:
	@echo "━━━  GET /echo  ━━━━━━━━━━━━━━━━━━━━━━━━━"
	$(CURL_T) $(ADDR)/echo

## GET /slow — блокирует воркер на 7 сек
slow:
	@echo "━━━  GET /slow (7 сек задержка)  ━━━━━━━━"
	$(CURL_T) $(ADDR)/slow

## GET /slow2 — блокирует воркер на 2 сек
slow2:
	@echo "━━━  GET /slow2 (2 сек задержка)  ━━━━━━━"
	$(CURL_T) $(ADDR)/slow2

## GET /crash — 500 Internal Server Error
crash:
	@echo "━━━  GET /crash  ━━━━━━━━━━━━━━━━━━━━━━━━"
	$(CURL_T) $(ADDR)/crash

## GET /not-found — 404
not-found:
	@echo "━━━  GET /not-found  ━━━━━━━━━━━━━━━━━━━━"
	$(CURL_T) $(ADDR)/not-found

# ── Статистика ─────────────────────────────────────────────────────────────────

## GET /status — JSON статистика сервера (красиво через python)
status:
	@echo "━━━  GET /status (JSON)  ━━━━━━━━━━━━━━━━"
	@$(CURL) $(ADDR)/status | python3 -m json.tool 2>/dev/null || $(CURL) $(ADDR)/status

## Следить за статусом каждые 1.5 сек (watch)
status-watch:
	@echo "━━━  Мониторинг /status каждые 1.5 сек  ━"
	@echo "     Ctrl+C чтобы остановить"
	@while true; do \
	    clear; \
	    echo "=== $$(date '+%H:%M:%S') === http://127.0.0.1:7878/status ==="; \
	    $(CURL) $(ADDR)/status | python3 -m json.tool 2>/dev/null || $(CURL) $(ADDR)/status; \
	    sleep 1.5; \
	done

# ── Verbose — видим заголовки ──────────────────────────────────────────────────

## GET / с заголовками запроса и ответа
headers:
	@echo "━━━  GET / (verbose, заголовки)  ━━━━━━━━"
	$(CURL_V) $(ADDR)/ 2>&1

## Пользовательские заголовки
custom-headers:
	@echo "━━━  GET / с кастомными заголовками  ━━━━"
	$(CURL_V) \
	    -H "X-Client-ID: rust-demo" \
	    -H "X-Request-Source: makefile" \
	    -H "Accept-Language: ru" \
	    $(ADDR)/ 2>&1

# ── Тайминги ──────────────────────────────────────────────────────────────────

## Детальные тайминги: DNS, connect, TTFB, total
timing:
	@echo "━━━  Тайминги GET /  ━━━━━━━━━━━━━━━━━━━━"
	@curl -s -o /dev/null \
	    -w "  DNS lookup:    %{time_namelookup}s\n  TCP connect:   %{time_connect}s\n  Time to 1 byte:%{time_starttransfer}s\n  Total:         %{time_total}s\n  Bytes recv:    %{size_download} bytes\n  HTTP status:   %{http_code}\n" \
	    $(ADDR)/

## Сравниваем тайминги /echo vs /slow2 vs /slow
timing-compare:
	@echo "━━━  Сравнение таймингов  ━━━━━━━━━━━━━━━"
	@echo "[1] /echo  ↓"
	@curl -s -o /dev/null -w "  total: %{time_total}s  status: %{http_code}\n" $(ADDR)/echo
	@echo "[2] /slow2 ↓"
	@curl -s -o /dev/null -w "  total: %{time_total}s  status: %{http_code}\n" $(ADDR)/slow2
	@echo "[3] /slow  ↓"
	@curl -s -o /dev/null -w "  total: %{time_total}s  status: %{http_code}\n" $(ADDR)/slow

# ── Параллельные запросы ───────────────────────────────────────────────────────

## 4 параллельных /echo — видно как воркеры разбирают запросы
parallel:
	@echo "━━━  4 параллельных GET /echo  ━━━━━━━━━━"
	@echo "     (смотри лог сервера — воркеры 0-3)"
	@$(CURL) $(ADDR)/echo & \
	 $(CURL) $(ADDR)/echo & \
	 $(CURL) $(ADDR)/echo & \
	 $(CURL) $(ADDR)/echo & \
	 wait
	@echo "  все 4 завершены"

## 4 параллельных /slow — заполняем весь пул (5 сек)
## 5-й запрос встанет в очередь — pending_in_queue = 1
slow-parallel:
	@echo "━━━  4×/slow + 1×/echo параллельно  ━━━━━"
	@echo "     Цель: занять все 4 воркера, 5-й встанет в очередь"
	@echo "     Смотри /status — pending_in_queue должен = 1"
	@$(CURL) $(ADDR)/slow > /dev/null & \
	 $(CURL) $(ADDR)/slow > /dev/null & \
	 $(CURL) $(ADDR)/slow > /dev/null & \
	 $(CURL) $(ADDR)/slow > /dev/null & \
	 sleep 0.3 && echo "  [+0.3s] шлём /echo — должен встать в очередь..." && \
	 $(CURL_T) $(ADDR)/echo & \
	 wait
	@echo "  все запросы завершены"

## Флуд: 10 быстрых запросов подряд к /echo
flood:
	@echo "━━━  10 запросов к /echo подряд  ━━━━━━━━"
	@for i in 1 2 3 4 5 6 7 8 9 10; do \
	    echo -n "  [$${i}] "; \
	    curl -s -o /dev/null -w "status: %{http_code}  time: %{time_total}s\n" $(ADDR)/echo; \
	done

## Смешанный флуд: разные маршруты
flood-mixed:
	@echo "━━━  Смешанный флуд (10 запросов)  ━━━━━━"
	@curl -s -o /dev/null -w "[1] /       status:%{http_code}\n" $(ADDR)/ &
	@curl -s -o /dev/null -w "[2] /echo   status:%{http_code}\n" $(ADDR)/echo &
	@curl -s -o /dev/null -w "[3] /slow2  status:%{http_code}\n" $(ADDR)/slow2 &
	@curl -s -o /dev/null -w "[4] /crash  status:%{http_code}\n" $(ADDR)/crash &
	@curl -s -o /dev/null -w "[5] /nope   status:%{http_code}\n" $(ADDR)/nope &
	@curl -s -o /dev/null -w "[6] /echo   status:%{http_code}\n" $(ADDR)/echo &
	@curl -s -o /dev/null -w "[7] /status status:%{http_code}\n" $(ADDR)/status &
	@curl -s -o /dev/null -w "[8] /echo   status:%{http_code}\n" $(ADDR)/echo &
	@curl -s -o /dev/null -w "[9] /slow2  status:%{http_code}\n" $(ADDR)/slow2 &
	@curl -s -o /dev/null -w "[10] /echo  status:%{http_code}\n" $(ADDR)/echo &
	@wait
	@echo "  флуд завершён"

# ── Полный демо-сценарий ───────────────────────────────────────────────────────

## Последовательный демо-тур по всем маршрутам
demo-full:
	@echo ""
	@echo "╔══════════════════════════════════════════════╗"
	@echo "║  🦀 Демонстрация Rust Multithreaded Server   ║"
	@echo "╚══════════════════════════════════════════════╝"
	@echo ""
	@echo "─── Шаг 1: ping-pong (/echo)"
	@$(CURL_T) $(ADDR)/echo
	@echo ""
	@echo "─── Шаг 2: главная страница (/)"
	@curl -s -o /dev/null -w "  статус: %{http_code}  байт: %{size_download}  время: %{time_total}s\n" $(ADDR)/
	@echo ""
	@echo "─── Шаг 3: 404"
	@$(CURL_T) $(ADDR)/i-do-not-exist
	@echo ""
	@echo "─── Шаг 4: 500"
	@$(CURL_T) $(ADDR)/crash
	@echo ""
	@echo "─── Шаг 5: статус сервера (JSON)"
	@$(CURL) $(ADDR)/status | python3 -m json.tool 2>/dev/null || $(CURL) $(ADDR)/status
	@echo ""
	@echo "─── Шаг 6: тайминги"
	@curl -s -o /dev/null -w "  /echo : %{time_total}s\n" $(ADDR)/echo
	@curl -s -o /dev/null -w "  /slow2: %{time_total}s\n" $(ADDR)/slow2
	@echo ""
	@echo "─── Шаг 7: финальная статистика"
	@$(CURL) $(ADDR)/status | python3 -m json.tool 2>/dev/null || $(CURL) $(ADDR)/status
	@echo ""
	@echo "╔══════════════════════════════════════════════╗"
	@echo "║  Демо завершён! Открой /status/pretty в браузере ║"
	@echo "╚══════════════════════════════════════════════╝"

## Демо очереди: заполни пул и смотри pending_in_queue в реальном времени
demo-queue:
	@echo ""
	@echo "━━━  Демо: заполняем пул, смотрим очередь  ━━━"
	@echo "     Запускаем 4×/slow (займут все воркеры)..."
	@$(CURL) $(ADDR)/slow > /dev/null &
	@$(CURL) $(ADDR)/slow > /dev/null &
	@$(CURL) $(ADDR)/slow > /dev/null &
	@$(CURL) $(ADDR)/slow > /dev/null &
	@sleep 0.5
	@echo "     [+0.5s] Пул занят. Шлём /echo (должен ждать в очереди)..."
	@$(CURL) $(ADDR)/echo > /dev/null &
	@$(CURL) $(ADDR)/echo > /dev/null &
	@echo "     Статус (pending_in_queue > 0 пока воркеры заняты):"
	@sleep 0.3 && $(CURL) $(ADDR)/status | python3 -m json.tool 2>/dev/null | grep -E "pending|active|total"
	@wait
	@echo "     Все завершены. Финальный статус:"
	@$(CURL) $(ADDR)/status | python3 -m json.tool 2>/dev/null | grep -E "pending|active|total"

# ── Справка ────────────────────────────────────────────────────────────────────

help:
	@echo ""
	@echo "  🦀  Rust Multithreaded Server — Makefile"
	@echo ""
	@echo "  ЗАПУСК"
	@echo "    make run              скомпилировать и запустить сервер"
	@echo "    make build            только скомпилировать"
	@echo ""
	@echo "  БАЗОВЫЕ CURL"
	@echo "    make get              GET /"
	@echo "    make echo             GET /echo  → pong"
	@echo "    make slow             GET /slow  (5 сек)"
	@echo "    make slow2            GET /slow2 (2 сек)"
	@echo "    make crash            GET /crash → 500"
	@echo "    make not-found        GET /not-found → 404"
	@echo ""
	@echo "  СТАТИСТИКА"
	@echo "    make status           GET /status (JSON)"
	@echo "    make status-watch     watch /status каждые 1.5 сек"
	@echo ""
	@echo "  ЗАГОЛОВКИ И ТАЙМИНГИ"
	@echo "    make headers          verbose с заголовками"
	@echo "    make custom-headers   запрос с кастомными заголовками"
	@echo "    make timing           детальные тайминги"
	@echo "    make timing-compare   сравнение /echo /slow2 /slow"
	@echo ""
	@echo "  ПАРАЛЛЕЛЬНОСТЬ"
	@echo "    make parallel         4 параллельных /echo"
	@echo "    make slow-parallel    4×/slow + 1×/echo (демо очереди)"
	@echo "    make flood            10 запросов подряд"
	@echo "    make flood-mixed      10 разных запросов параллельно"
	@echo ""
	@echo "  ДЕМО"
	@echo "    make demo-full        полный тур по всем маршрутам"
	@echo "    make demo-queue       демо заполненного пула"
	@echo ""