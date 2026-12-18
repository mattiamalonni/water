#!/bin/bash
# Regenerate the README pictures (docs/screenshots/*.png, docs/icon.png) from a
# throw-away demo config, so your own settings and history are never used.
set -euo pipefail
cd "$(dirname "$0")/.."

export MACOSX_DEPLOYMENT_TARGET=13.0
cargo build --release

DEMO="$(mktemp -d)"
CONFIG_DIR="$DEMO/Library/Application Support/water"
mkdir -p "$CONFIG_DIR" docs/screenshots

python3 - "$CONFIG_DIR/config.json" <<'PY'
import datetime, json, sys
today = datetime.date.today()
day = lambda i: (today - datetime.timedelta(days=i)).isoformat()
drank_pattern = [8, 9, 8, 10, 8, 6, 5, 9, 8, 7, 4, 8, 10, 9]
history = {day(i): drank_pattern[i % len(drank_pattern)] for i in range(1, 75)}
# A fresh streak: the last few days reached the goal of 8.
for i in range(1, 5):
    history[day(i)] = 8 + i % 3
snoozes = {day(i): [0, 1, 2, 1, 0, 3, 1][i % 7] for i in range(1, 75)}
dismissals = {day(i): [1, 0, 2, 0, 1, 4, 0][i % 7] for i in range(1, 75)}
config = {
    "interval_secs": 45 * 60, "glasses": 5, "day": today.isoformat(),
    "autostart": False, "sound": True, "language": "en", "goal": 8,
    "stop_at_goal": False, "skip_when_away": True, "skip_in_meetings": True,
    "weekly_summary": True, "tray_style": "count", "show_in_dock": False,
    "quiet_hours": [
        {"start": 22 * 60, "end": 7 * 60, "days": 31},
        {"start": 12 * 60, "end": 14 * 60, "days": 127},
    ],
    "history": history, "snoozes": snoozes, "dismissals": dismissals,
}
json.dump(config, open(sys.argv[1], "w"), indent=2)
PY

HOME="$DEMO" target/release/water --write-screenshots docs/screenshots
target/release/water --write-icon docs/icon-1024.png
sips -z 256 256 docs/icon-1024.png --out docs/icon.png >/dev/null
rm -f docs/icon-1024.png
rm -rf "$DEMO"
ls -lh docs/screenshots docs/icon.png
