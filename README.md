This build contains the original game's own files, for the private use of the person who owns the game, on their own computer. It must not be shared or published.

# LUMA 3.2.8 – League Utility & Match Assistant

Your own helper for League of Legends:

- **Accepting matches automatically**: with an optional delay, and never against your own decline.
- **Runes, summoner spells and items automatically**:
  - runes and spells follow Riot's recommendation for your champion, role and mode;
  - items are calculated from real games and placed in the shop as the "Recommended" page.
- **Opens and closes with League**: start LUMA once; from then on a small helper without a window starts with Windows, opens LUMA as soon as you start the League client and closes it 5 seconds after the client is closed. You can turn this off in Einstellungen → "Starten & Beenden".
- **Your profile, like Blitz and OP.GG, right in the window** ("Mein Profil"): rank with LP bar, LP history (LUMA records it from now on), champion performance, players you often play with, roles, play style, when you play, and your games grouped by day with all ten players (the client only gives the newest 20; LUMA keeps your own older games, so your profile grows with every game). Tabs: Übersicht, Champion-Pool, LP-Verlauf. Searched players get the same page.
- **"Heute" card**: on your profile, today's results at a glance: wins and losses, win rate, average KDA, time played, Solo/Duo LP won or lost today (only when you played Solo/Duo today) and a row of today's champions with a win/loss line. After 3 losses in a row it suggests a short break.
- **Tidy sidebar that folds away**: only the five main pages (Live, Spieler suchen, Mein Profil, Runen & Items, Pick & Ban). The meta pages sit in a "Meta" group that folds open on click. Settings and the log are small icons at the bottom. The button next to them (or Ctrl+B) shrinks the sidebar to icons only, and LUMA remembers the choice.
- **Live page like the old LUMA, build first**: in champion select and in game the page starts with a banner "DU SPIELST <champion>" (champion splash, mode, whether the build is set, summoner spells), then only what matters in that mode – ARAM: Mayhem shows the best augments in three columns (Prismatisch, Gold, Silber, each with games, win rate and score), Summoner's Rift shows runes & spells, plain ARAM and Arena show no runes – next to the recommended build (core items numbered in buy order with arrows and names, then situational items and boots). The players follow below. If LUMA only opens during a game, the recommendation is still shown.
- **Teammates and opponents with statistics, right in the window**: name with summoner level (small), then rank, win rate, KDA, games on the champion, mastery, streaks. Click a player to see their last games. Player search by Riot ID right in the app ("Spieler suchen" page, Ctrl+K jumps there, last searches kept); click a game to see both teams with all ten players, and click any name to open their profile.
- **Pick & Ban**: optional auto ban and auto pick from your own lists (one list per role plus "Alle Rollen"); never bans what a teammate hovers, and leaves your own choice alone.
- **Tier-Liste, Augmente, TFT-Items, News**: tier lists per mode (and role) from the games LUMA has seen, the best ARAM: Mayhem augments per champion, all items and recipes of the current TFT set, and the newest patch notes.
- **Deutsch or English**: Einstellungen → "Sprache" switches the whole app at once; champion, item, rune and augment names and the patch notes are reloaded in that language (rank names, drop-downs and combined texts included). Without a saved choice LUMA follows the Windows language. The installer has its own DE/EN switch.
- **Bigger window that adapts**: opens at 1520 × 940 (never larger than the screen) and remembers its last size; cards, columns and the profile grow with the window.
- **Quick animations**: things fade in within about 0.2 s, rows follow each other by at most 0.15 s; they also run smoothly while League (or another window) is in front.
- **Lighter in the background** (3.2.4): pure decoration (pulsing dots, breathing status field) only moves while LUMA is the active window, so LUMA no longer redraws all the time while you play.
- **Short notifications** (3.2.4): "Runen gesetzt ✓", "Spiel angenommen", auto ban/pick and errors pop up briefly at the bottom right and fade away by themselves. Loading players show shimmering placeholders, and the champion banner slides in.
- **Larger text**: all text is 12 % larger than before, with the same arrangement. Texts that are too long for their place are written a little smaller first and only then shortened with "…"; a player's level always stays visible and a long name drops its #tag first.
- **Who plays together** (3.2.6): in champion select and in game, players in a party (Duo, Trio, Party ×4/×5) get the same colour, a coloured edge and a "Duo"/"Trio" chip – in your team and among the enemies. Your own party comes from your lobby; for everyone else LUMA looks at who was on the same team at least twice in their recent games. Hover a row to see with whom.
- **Your last game at a glance** (3.2.7): on your profile a card shows your newest game: win or loss, champion, mode, K/D/A, CS, damage and gold per minute, each compared with your average (▲ better, ▼ worse), and for Solo/Duo the LP it brought.
- **Calm start page** (3.2.8): before a game the Live page only shows the status (ready, searching, game found) and which profile is signed in, with a link to "Mein Profil". Games, form, "Letztes Spiel" and "Heute" are on "Mein Profil".
- **Own line icons** (3.2.8): the sidebar, settings and log buttons and the values of the "Letztes Spiel" card use LUMA's own drawn line icons instead of coloured emoji; they move a little when you point at them (the magnifier tilts, the gear turns, the waves of "Live" open) and the chosen page's icon pops briefly. The values of "Letztes Spiel" count up when the card appears.
- **"Kennst du schon"** (3.2.7): in champion select and in game, players who were in your recent games show "3× mit dir", "1× gegen dich" under their name (hover for wins with/against them).
- **Windows notification with sound** (3.2.7): while LUMA is in the background (e.g. League is in front) Windows shows "Spiel gefunden!" (and the taskbar button flashes) and "Build gesetzt ✓". Einstellungen → "Windows-Meldungen" turns it off and has a "Probemeldung" button. If Windows notifications are turned off for all apps, LUMA says so there and only plays the sound.
- **Form curve and last 20** (3.2.7, like the old LUMA's Stats page): the profile shows "Letzte 10: x %" with the difference to your overall win rate, a form curve (win rate of the 10 games before each point, dashed 50 % line) and your last 20 results as W/L squares.
- **Update check fixed** (3.2.5): before, "Suche nach Updates …" never finished. Coming from 3.2.4 or older, install 3.2.5 once with `LUMA-Setup.exe` from GitHub; after that LUMA finds new versions by itself.
- **Updates from GitHub**: new versions are published as releases of the private repository `MrLosterino/luma`. LUMA checks it at every start (with this PC's GitHub login) and shows "Update verfügbar" → "Jetzt aktualisieren" → "Neu starten". To publish a new version: raise the version in `Cargo.toml`, then run `github-release.cmd`.
- **Updates from inside LUMA**: Einstellungen → "Updates" (leave empty for GitHub) also takes a folder (also one shared with friends, e.g. OneDrive or Dropbox), a web address or a file as update source. A newer LUMA shows a bar with "Jetzt aktualisieren", then "Neu starten"; you can also simply drag a newer `LUMA.exe` or `LUMA-Setup.exe` into the window. "Diese Version für andere bereitstellen" puts your LUMA into the shared folder so the others can update from it. Works from 3.2.0 on (older files carry no version mark).
- **Installer with update folder**: `LUMA-Setup.exe` can give LUMA an update folder right away (for example a OneDrive or Dropbox folder you share with friends; started from such a folder it suggests that folder itself) and can put itself there as `LUMA-Setup.exe` for the others. Installing over an older LUMA shows "Update x → y"; an open LUMA window closes and the new one opens.
- **Self-check**: the Log page shows whether opening/closing with League, auto ban, auto pick, ranked players and roles worked in your real games (only results and counts, no names).
- **No login needed**: LUMA uses the League client you are already logged into. It never asks for or stores a password.

## Start
- **`dist\LUMA-Setup.exe`** – the installer: installs LUMA for your Windows account only (no admin rights) into `%LOCALAPPDATA%\Programs\LUMA`, with a Start menu entry and a desktop shortcut, and lists it under Windows Settings → Apps, where "Deinstallieren" removes it again (settings and statistics stay). Running a newer setup updates LUMA, even while it is running.
- **`dist\LUMA.exe`** – one file, needs only Windows 10/11, no installation. You could copy it to another computer; it finds League there by itself (no fixed paths: last known folder, the running client, Riot's install list, the Windows uninstall entry, then every drive).
- `exe-bauen.cmd` builds `dist\LUMA.exe` and `dist\LUMA-Setup.exe` again (needs Rust). `target\release\luma.exe` is the same program.
- On a normal start LUMA adds the Windows autostart entry "LUMA Companion" (current user only, `luma.exe --watch`). Turning the setting off removes it again.
- Only one LUMA window is open at a time.
- Start League of Legends; the app connects by itself. No API key is needed.

## Settings
- Stored in `%APPDATA%\LUMA Companion\settings.json`; your LP history in `lp_history.json` and the found League folder in `league_dir.txt` in the same folder (older settings from `%APPDATA%\RiftCompanion` are moved over).
- `language` (`de` or `en`) and `window_size` (last window size) are stored there too.
- On the first start, the settings are taken over from your LUMA installation: auto-accept, delay, runes, community server, lockfile path.
- Your Riot API key is **not** read or used.

## Test options
- `--self-test result.json`: simulated run, checks movement, actions and display.
- `--screenshot image.png`: test image of the in-game view (`LUMA_SHOT_PAGE=profile`, `search`, `tier`, `augments`, `tft`, `news` or `pickban` for other pages; `LUMA_LANG=en` for English).
- `--update-apply-test <source> <report.json>`: applies an update only to a copy of LUMA in the temp folder; `LUMA_SHOT_UPDATE=found` shows a found update in test images. `LUMA-Setup.exe --extract <file>` only writes the LUMA.exe it carries.
- How to update (in short): put the newer `LUMA-Setup.exe` into your update folder (or start it, or drag it into the LUMA window). LUMA shows "Update verfügbar" at the top → "Jetzt aktualisieren" → "Neu starten". Details in `dist\So-funktionieren-Updates.txt`.
- Installer: `LUMA-Setup.exe --test-dir <folder>` only places the program file; `LUMA-Setup.exe --test-full <folder>` installs and uninstalls completely inside that folder with its own registry key (`HKCU\Software\LUMA-Setup-Test`, deleted afterwards) and writes `report.txt` – the real Apps list, desktop, Start menu and autostart are not touched.

More in `MECHANICS.md` (how it works) and `CREDITS.md` (sources).
