# Privacy

Water does not collect, send or share any data. It has no network code, no accounts, no analytics and no crash reporting.

**What it stores.** Your settings live in `~/Library/Application Support/water/config.json` and your history (glasses, snoozes, dismissed reminders per day) in `history.sqlite` next to it, both on your Mac. Deleting those files, or using *History → Erase all history* (history only), removes them.

**Permissions it may ask for.**

- *Notifications* — to show the reminders. Without them Water cannot work.
- *Calendar* (optional, only if you turn on "Skip during meetings") — it reads whether an event with other participants is happening right now. Event contents are never stored or sent anywhere.
- *Camera state* (same option) — it only checks whether a camera is currently in use, to detect a video call. It never accesses video or audio.
- *Login item* (optional) — to start Water when you log in. You can remove it in System Settings → General → Login Items.

**Diagnostics.** The About tab can copy a short text with app and macOS versions and your settings. It never includes your history, and nothing is sent unless you paste it somewhere yourself.
