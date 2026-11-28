#!/bin/sh
# Put ghostwriter, its instructions and the task manager on a reMarkable Paper Pro Move.
#
#   move/install.sh <move-ip>
#
# Needs: developer mode on the Move, SSH to it as root with a key, and xovi with AppLoad
# installed for the AI button and the task manager. Build it first with move/build.sh.
#
# It copies files only. Your settings (/home/root/.ghostwriter.toml) are never touched; the
# services and the xovi files are installed by the steps it prints at the end, as on the Paper Pro.
set -e
cd "$(dirname "$0")/.."

MOVE="$1"
[ -n "$MOVE" ] || { echo "usage: move/install.sh <move-ip>" >&2; exit 1; }
SSH="ssh -o ConnectTimeout=10 root@$MOVE"

BIN=target/move/release/ghostwriter
[ -f "$BIN" ] || BIN=target/move/aarch64-unknown-linux-gnu/release/ghostwriter
[ -f "$BIN" ] || { echo "no Move build: run move/build.sh first" >&2; exit 1; }

# Only onto a Paper Pro Move: the build lays out its page for the Move's screen
if ! $SSH 'grep -q "chiappa" /etc/hwrevision' </dev/null; then
    echo "$MOVE is not a Paper Pro Move (no chiappa in /etc/hwrevision): not installing" >&2
    exit 1
fi

$SSH 'mkdir -p /home/root/ghostwriter' </dev/null
# Running already: stopped while the program is replaced, and started again after
RUNNING=$($SSH 'systemctl is-active ghostwriter 2>/dev/null || true' </dev/null)
[ "$RUNNING" = active ] && $SSH 'systemctl stop ghostwriter' </dev/null
$SSH '[ -f /home/root/ghostwriter/ghostwriter ] && cp /home/root/ghostwriter/ghostwriter /home/root/ghostwriter/ghostwriter.prev || true' </dev/null

scp "$BIN" \
    prompts/notebook_assistant.json prompts/notebook_answers.json prompts/notebook_corrections.json \
    prompts/notebook_dm.json prompts/notebook_illustrator.json \
    xovi/gwctl xovi/ghostwriter.service xovi/xovi-autostart.service xovi/xovi-autostart.sh \
    xovi/install-services.sh xovi/ai-button.svg xovi/ai-button-busy.svg xovi/ai-button-next.svg \
    xovi/systop xovi/system-icon.svg \
    "root@$MOVE:/home/root/ghostwriter/"
$SSH 'chmod +x /home/root/ghostwriter/ghostwriter /home/root/ghostwriter/gwctl /home/root/ghostwriter/systop /home/root/ghostwriter/*.sh' </dev/null
[ "$RUNNING" = active ] && $SSH 'systemctl start ghostwriter' </dev/null

echo
echo "Copied to $MOVE:/home/root/ghostwriter (the old program, if any, is ghostwriter.prev)."
if ! $SSH '[ -f /home/root/.ghostwriter.toml ]' </dev/null; then
    echo
    echo "Next, as on the Paper Pro (see move/README.md):"
    echo "  1. write /home/root/.ghostwriter.toml with your PC's address and model"
    echo "  2. ssh root@$MOVE /home/root/ghostwriter/install-services.sh && systemctl start ghostwriter"
    echo "  3. scp xovi/ghostwriter-button.qmd xovi/system-monitor.qmd root@$MOVE:/home/root/xovi/exthome/qt-resource-rebuilder/"
    echo "     then restart xochitl (systemctl restart xochitl) for the AI button and the task manager"
fi
