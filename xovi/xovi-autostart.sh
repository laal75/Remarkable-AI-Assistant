#!/bin/sh
# Start xovi (AppLoad, the AI toolbar button) at boot, with two safety nets, so that a
# crashing extension cannot leave the tablet rebooting over and over:
#
#  - Only on the OS version it was set up on. After a reMarkable update, extensions and
#    the hashtable may no longer fit: then it stays stock until set up again with
#        /home/root/ghostwriter/xovi-autostart.sh accept-os
#  - Only if the last automatic start settled: xochitl running with xovi 90 seconds on.
#    If not (it crashed, the tablet rebooted), automatic starting turns itself off until
#        /home/root/ghostwriter/xovi-autostart.sh enable
#
# Run at boot by xovi-autostart.service. Logs to the journal.

STATE=/home/root/.xovi-autostart
PENDING=$STATE/pending
DISABLED=$STATE/disabled
OS_FILE=$STATE/os-version
OS=$(cat /etc/version 2>/dev/null)

mkdir -p "$STATE"

case "$1" in
    enable)
        rm -f "$DISABLED" "$PENDING"
        echo "xovi autostart enabled"
        exit 0
        ;;
    disable)
        touch "$DISABLED"
        echo "xovi autostart disabled"
        exit 0
        ;;
    accept-os)
        echo "$OS" > "$OS_FILE"
        rm -f "$DISABLED" "$PENDING"
        echo "xovi autostart set up for OS $OS"
        exit 0
        ;;
    status)
        echo "os now: $OS, set up for: $(cat "$OS_FILE" 2>/dev/null)"
        [ -e "$DISABLED" ] && echo "disabled" || echo "enabled"
        [ -e "$PENDING" ] && echo "an automatic start has not settled"
        exit 0
        ;;
esac

# At boot
if [ -e "$PENDING" ]; then
    echo "The last automatic start of xovi did not settle; not starting it again. To try again: $0 enable"
    rm -f "$PENDING"
    touch "$DISABLED"
    exit 0
fi
if [ -e "$DISABLED" ]; then
    echo "xovi autostart is disabled; to turn it on: $0 enable"
    exit 0
fi
if [ "$OS" != "$(cat "$OS_FILE" 2>/dev/null)" ]; then
    echo "The OS is $OS, not the one xovi autostart was set up on ($(cat "$OS_FILE" 2>/dev/null)); not starting xovi. Once xovi works on it: $0 accept-os"
    exit 0
fi

# Give xochitl time to come up stock first
sleep 15
echo "Starting xovi"
touch "$PENDING"
sync
/home/root/xovi/start

# Settled if xochitl is running with xovi a while later
sleep 90
pid=$(pidof xochitl)
if [ -n "$pid" ] && tr '\0' '\n' < "/proc/$pid/environ" | grep -q '^LD_PRELOAD=/home/root/xovi/xovi.so'; then
    rm -f "$PENDING"
    echo "xovi is running"
else
    echo "xochitl is not running with xovi; leaving the start marked as not settled"
fi
