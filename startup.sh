#!/usr/bin/env bash
# Start everything on this PC that the reMarkable's ghostwriter needs, and check the tablet.
#
#   ./startup.sh            start (the default): LM Studio's server, the portrait server; then check
#   ./startup.sh status     what is running, here and on the tablet
#   ./startup.sh stop       stop the portrait server (LM Studio is left running)
#   ./startup.sh restart    stop, then start
#   ./startup.sh logs       follow the portrait server's log
#   ./startup.sh setup      (again) ask for this machine's settings: the tablet's address, the Python
#
# Settings, from the environment:
#   TABLET        the tablet's address               (default 10.11.99.1, over USB)
#   LMSTUDIO_PORT LM Studio's server port            (default 1234)
#   PORTRAIT_PORT the portrait server's port         (default 7861; ghostwriter looks for it there)
#   PORTRAIT_PY   the Python with torch (and CUDA)   (asked for the first time; else python3)
#   PORTRAIT_LIBS where diffusers is installed       (default <AI-Assistant>/python-libs)
#   PORTRAIT_MODEL the SDXL-Turbo model folder       (default <AI-Assistant>/models/sdxl-turbo)
#   RMAPI         the rmapi program                  (default <AI-Assistant>/bin/rmapi)
#
# <AI-Assistant> is the folder this ghostwriter folder is in: it holds everything else needed.
# Settings can also be kept in <AI-Assistant>/startup.env (e.g. TABLET=192.168.1.50), which is
# read first.

set -u

HERE="$(cd "$(dirname "$(readlink -f "${BASH_SOURCE[0]}")")" && pwd)"
ROOT="$(dirname "$HERE")"
SETTINGS="$ROOT/startup.env"

ok()   { printf '  \033[32mok\033[0m    %s\n' "$*"; }
warn() { printf '  \033[33mwarn\033[0m  %s\n' "$*"; }
bad()  { printf '  \033[31mfail\033[0m  %s\n' "$*"; }

# Ask for this machine's own settings, and keep them in startup.env, out of the repository
setup() {
    local tablet python
    echo "Setting up: answers are kept in $SETTINGS"
    read -r -p "  The tablet's address (its Wi-Fi IP, from Settings > Help > Copyrights and licenses; 10.11.99.1 over USB) [${TABLET:-10.11.99.1}]: " tablet
    tablet="${tablet:-${TABLET:-10.11.99.1}}"
    read -r -p "  The Python with torch and CUDA, for portraits [${PORTRAIT_PY:-python3}]: " python
    python="${python:-${PORTRAIT_PY:-python3}}"
    python="${python/#\~/$HOME}"
    if ! "$python" -c "import torch; assert torch.cuda.is_available()" >/dev/null 2>&1; then
        warn "$python has no torch with CUDA: portraits will not work until it has (startup.sh setup to change it)"
    fi
    {
        echo "# This machine's settings for startup.sh (startup.sh setup asks for them again)"
        echo "TABLET=$tablet"
        echo "PORTRAIT_PY=$python"
    } >"$SETTINGS"
    ok "Kept in $SETTINGS"
}

if [ -f "$SETTINGS" ]; then
    . "$SETTINGS"
elif [ -t 0 ] && [ "${1:-start}" != setup ]; then
    # A first run, by someone at the keyboard: ask
    TABLET="" PORTRAIT_PY=""
    setup
    . "$SETTINGS"
fi
TABLET="${TABLET:-10.11.99.1}"
LMSTUDIO_PORT="${LMSTUDIO_PORT:-1234}"
PORTRAIT_PORT="${PORTRAIT_PORT:-7861}"
PORTRAIT_PY="${PORTRAIT_PY:-python3}"
PORTRAIT_LIBS="${PORTRAIT_LIBS:-$ROOT/python-libs}"
PORTRAIT_MODEL="${PORTRAIT_MODEL:-$ROOT/models/sdxl-turbo}"
RMAPI="${RMAPI:-$ROOT/bin/rmapi}"
PORTRAIT_DIR="$ROOT/data/portraits"
COMPANION_DIR="$ROOT/data/companion"
PORTRAIT_LOG="$PORTRAIT_DIR/server.log"
PORTRAIT_PID="$PORTRAIT_DIR/server.pid"
LMS="$HOME/.lmstudio/bin/lms"


lmstudio_up() { curl -s -m 3 "http://127.0.0.1:$LMSTUDIO_PORT/v1/models" >/dev/null 2>&1; }
portrait_up() { [ "$(curl -s -m 3 "http://127.0.0.1:$PORTRAIT_PORT/health" 2>/dev/null)" = ok ]; }

start_lmstudio() {
    if lmstudio_up; then
        ok "LM Studio's server is running on port $LMSTUDIO_PORT"
        return
    fi
    if [ -x "$LMS" ]; then
        echo "  Starting LM Studio's server..."
        "$LMS" server start --port "$LMSTUDIO_PORT" >/dev/null 2>&1
        for _ in $(seq 1 20); do lmstudio_up && break; sleep 1; done
    fi
    if lmstudio_up; then
        ok "LM Studio's server started on port $LMSTUDIO_PORT"
    else
        bad "LM Studio's server is not answering on port $LMSTUDIO_PORT: open LM Studio and start its server (serve on the local network)"
    fi
}

start_portraits() {
    if portrait_up; then
        ok "Portrait server is running on port $PORTRAIT_PORT"
        return
    fi
    if [ ! -f "$PORTRAIT_MODEL/model_index.json" ]; then
        bad "No SDXL-Turbo model in $PORTRAIT_MODEL: portraits will not work"
        return
    fi
    mkdir -p "$PORTRAIT_DIR"
    echo "  Starting the portrait server (log: $PORTRAIT_LOG)..."
    HF_HUB_OFFLINE=1 PYTHONPATH="$PORTRAIT_LIBS" setsid nohup "$PORTRAIT_PY" "$HERE/tools/portrait_server.py" \
        --model "$PORTRAIT_MODEL" --port "$PORTRAIT_PORT" --keep "$PORTRAIT_DIR" --companion-dir "$COMPANION_DIR" --rmapi "$RMAPI" \
        >>"$PORTRAIT_LOG" 2>&1 </dev/null &
    echo $! >"$PORTRAIT_PID"
    for _ in $(seq 1 60); do portrait_up && break; sleep 1; done
    if portrait_up; then
        ok "Portrait server started on port $PORTRAIT_PORT (the model loads on the first portrait, about 40 s)"
    else
        bad "Portrait server did not start: see $PORTRAIT_LOG"
    fi
}

stop_portraits() {
    local stopped=no
    if [ -f "$PORTRAIT_PID" ] && kill "$(cat "$PORTRAIT_PID")" 2>/dev/null; then
        stopped=yes
    fi
    rm -f "$PORTRAIT_PID"
    # One started some other way
    if pkill -f "tools/portrait_server.py" 2>/dev/null; then
        stopped=yes
    fi
    for _ in $(seq 1 10); do portrait_up || break; sleep 1; done
    if [ "$stopped" = yes ]; then ok "Portrait server stopped"; else ok "Portrait server was not running"; fi
}

check_here() {
    echo "This PC:"
    if lmstudio_up; then ok "LM Studio's server on port $LMSTUDIO_PORT"; else bad "LM Studio's server is not answering on port $LMSTUDIO_PORT"; fi
    if [ -x "$LMS" ]; then
        local loaded
        loaded="$("$LMS" ps 2>/dev/null | awk 'NR > 1 && NF > 1 && $1 != "IDENTIFIER" {print $1}' | paste -sd ',' - | sed 's/,/, /g')"
        [ -n "$loaded" ] && printf '        models loaded: %s\n' "$loaded"
    fi
    if portrait_up; then ok "Portrait server on port $PORTRAIT_PORT"; else warn "Portrait server is not running (portraits will not work)"; fi
    check_rmapi
}

check_rmapi() {
    if [ ! -x "$RMAPI" ]; then
        warn "rmapi is not installed: maps and portraits are drawn in the notebook instead of the colour PDF"
        echo "        build it: cd $ROOT/rmapi-src && go build -o $RMAPI .   then link it: $RMAPI"
    elif [ ! -f "$HOME/.config/rmapi/rmapi.conf" ]; then
        warn "rmapi is not linked to your reMarkable account yet: run $RMAPI once and enter the code it asks for"
    else
        ok "rmapi is linked: maps and portraits go to the colour PDF"
    fi
}

check_tablet() {
    echo "The tablet ($TABLET):"
    # It does not answer pings: its SSH port is tried instead
    if ! timeout 4 bash -c "</dev/tcp/$TABLET/22" 2>/dev/null; then
        bad "Not reachable: is it awake and on the same Wi-Fi?"
        return
    fi
    local report
    report="$(ssh -o BatchMode=yes -o ConnectTimeout=5 "root@$TABLET" "
        echo service=\$(systemctl is-active ghostwriter)
        echo settings=\$(/home/root/ghostwriter/gwctl status 2>/dev/null)
        base=\$(sed -n 's/^engine_base_url *= *\"\\(.*\\)\"/\\1/p' /home/root/.ghostwriter.toml)
        echo base=\$base
        host=\$(echo \$base | sed 's|^[a-z]*://||; s|[:/].*||')
        wget -q -O /dev/null -T 5 \$base/v1/models && echo model_server=ok || echo model_server=fail
        [ \"\$(wget -q -O - -T 5 http://\$host:$PORTRAIT_PORT/health)\" = ok ] && echo portraits=ok || echo portraits=fail
    " 2>/dev/null)"
    if [ -z "$report" ]; then
        warn "Reachable, but SSH with a key did not work (ssh root@$TABLET to check by hand)"
        return
    fi
    local service settings base model_server portraits
    service="$(sed -n 's/^service=//p' <<<"$report")"
    settings="$(sed -n 's/^settings=//p' <<<"$report")"
    base="$(sed -n 's/^base=//p' <<<"$report")"
    model_server="$(sed -n 's/^model_server=//p' <<<"$report")"
    portraits="$(sed -n 's/^portraits=//p' <<<"$report")"
    if [ "$service" = active ]; then ok "ghostwriter is running: $settings"; else bad "ghostwriter is $service (on the tablet: systemctl start ghostwriter)"; fi
    if [ "$model_server" = ok ]; then ok "It reaches LM Studio at $base"; else bad "It cannot reach LM Studio at $base"; fi
    if [ "$portraits" = ok ]; then ok "It reaches the portrait server"; else warn "It cannot reach the portrait server on port $PORTRAIT_PORT"; fi
}

case "${1:-start}" in
    start)
        echo "Starting:"
        start_lmstudio
        start_portraits
        check_rmapi
        check_tablet
        ;;
    stop)
        stop_portraits
        ;;
    restart)
        stop_portraits
        start_lmstudio
        start_portraits
        check_tablet
        ;;
    status)
        check_here
        check_tablet
        ;;
    logs)
        exec tail -n 40 -f "$PORTRAIT_LOG"
        ;;
    setup)
        setup
        ;;
    *)
        echo "usage: $0 [start|status|stop|restart|logs|setup]" >&2
        exit 1
        ;;
esac
