#!/bin/sh
# Install ghostwriter.service and xovi-autostart.service so they survive a reboot.
#
# On a Paper Pro, /etc is an overlay whose writable layer is in RAM: a file written to
# /etc is gone after a reboot. This writes under the overlay, to the real root
# filesystem, the way remagic persists its files: remount / read-write, bind-mount /
# elsewhere (which shows the real /etc), copy, sync, and put / back read-only.
# The root filesystem is replaced by a reMarkable OS update; run this again after one.
set -e

DIR=/home/root/ghostwriter
UNITS="ghostwriter.service xovi-autostart.service"

grep -qE "reMarkable (Ferrari|Chiappa|Tatsu)" /proc/device-tree/model || {
    echo "refusing to install on an unknown device" >&2
    exit 1
}

mount -o remount,rw /
BIND=$(mktemp -d)
cleanup() {
    umount "$BIND" 2>/dev/null || true
    rmdir "$BIND" 2>/dev/null || true
    mount -o remount,ro / 2>/dev/null || true
}
trap cleanup EXIT

mount --bind / "$BIND"
REAL_ETC="$BIND/etc/systemd/system"
mkdir -p "$REAL_ETC/multi-user.target.wants"
for unit in $UNITS; do
    cp "$DIR/$unit" "$REAL_ETC/$unit"
    ln -sf "/etc/systemd/system/$unit" "$REAL_ETC/multi-user.target.wants/$unit"
    echo "installed $unit"
done
sync
cleanup
trap - EXIT

# A copy written to /etc before, in the RAM layer, still shows over the real one until
# the next reboot; it is the same file, so it is left for the reboot to clear
systemctl daemon-reload
echo "done"
