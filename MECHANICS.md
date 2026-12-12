# How it works

The values are in `mechanics.json`. Each value has a source (Blitz file, LUMA file, Riot interface) or is marked `"estimated": true`.

## What was decompiled
- **Blitz.exe** (180 MB) is only the Electron runtime (browser and Node.js):
  - it contains no League terms; searches for "ready-check" and "lol-" returned 0 hits;
  - its only relevant function is `0x1403c3560`, which loads `app.asar`, the JavaScript app package.
- **Blitz's own native code** is the module `resources/binaries/blitz_core.node` (C++, Blitz's source folder `blitz-core\lib`). It holds Blitz's client detection, which was decompiled with Deep mode (Ghidra) and is now used the same way here:

| Blitz function | Address in blitz_core.node | Rule (from the pseudo-C) | Here |
|---|---|---|---|
| `util::findProcessId(name)` | `0x180040be0` | `CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS=2)` and `Process32FirstW/NextW` (entry size 0x238); exact, case-sensitive name match; first hit wins; returns −1 if none | `winproc::find_process_id` |
| `getProcessCommandLine(pid)` | `0x180023080` → `0x180023320` | `OpenProcess(0x410)`, then `NtQueryInformationProcess(class 0, 0x30 bytes)`, then read the PEB (0x2c8 bytes) → `ProcessParameters` at PEB+0x20 (read 0x80 bytes) → `CommandLine.Length` at +0x70, `.Buffer` at +0x78; returns empty text on failure | `winproc::process_command_line` |
| Listening port of a PID | `0x1800222b0` | `GetExtendedTcpTable(AF_INET=2, TCP_TABLE_OWNER_PID_LISTENER=3)`; the first row whose owner PID matches gives `ntohs(localPort)`; otherwise −1 | `winproc::listening_port` (fallback when `--app-port` is missing) |
| Process watcher | `0x18004ca20` (+ receiver `0x18004c3a0`) | WMI `ROOT\CIMV2`: `SELECT * FROM __InstanceOperationEvent WITHIN 1 WHERE TargetInstance ISA 'Win32_Process' AND TargetInstance.Name = '<name>'`; on each event it reads `TargetInstance.CommandLine` | probe interval 1 s (`PROCESS_PROBE_INTERVAL`) instead of the earlier 15 s |

- **What is not in native code:** auto-accept, runes, items and player statistics are in Blitz's JavaScript (`app.asar`) or on Blitz's server, not in a native function. Their rules are taken from that JavaScript (`items.js`) and from your LUMA copy; the sources are in `mechanics.json`.

## Connection
- The app talks to the running League client over its local interface (`https://127.0.0.1:<port>`, user `riot`).
- **Order:** first the manual lockfile path, then the `Lockfile` in the League folder. Then it does what Blitz does:
  - find the `LeagueClientUx.exe` process (`0x180040be0`);
  - read its command line from process memory (`0x180023320`): `--app-port=` and `--remoting-auth-token=`;
  - take the port from the process's TCP table if needed (`0x1800222b0`);
  - read the League folder from the process path.
- The process check runs at most once per second, the same as Blitz's watcher (`WITHIN 1`, `0x18004ca20`). The earlier PowerShell query is gone.
- **Finding League on any computer (no fixed paths):** LUMA looks for the League folder in this order and uses the first folder that contains `LeagueClient.exe` (or `Config` and `Game`):
  1. the folder it found last time (`%APPDATA%\LUMA Companion\league_dir.txt`, written whenever a connection works);
  2. the folder of the running `LeagueClientUx.exe` / `LeagueClient.exe` process;
  3. `%PROGRAMDATA%\Riot Games\RiotClientInstalls.json`;
  4. the Windows uninstall entry "Riot Game league_of_legends.live" (`InstallLocation`, current user, all users and 32-bit view);
  5. every fixed drive (C:, D:, …) with `Riot Games\League of Legends`, `Games\Riot Games\League of Legends`, `Program Files\Riot Games\League of Legends` and `Games\League of Legends`.
- In the game it reads the live scores from the Riot Live Client API (port 2999).
- Test: `--probe <program.exe> <file.json>` shows the PID, path, command-line length and listening port, as Blitz's functions would return them.

## Opening and closing with League
- **Helper:** `luma.exe --watch` runs without a window. A normal start of LUMA registers it in Windows autostart (`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, value "LUMA Companion") and starts it if it isn't running yet.
- **Opening:** the helper looks for `LeagueClientUx.exe` once per second, the same rhythm as Blitz's process watcher (`WITHIN 1`, `0x18004ca20`), using the same process search (`0x180040be0`).
  - When the client newly appears and no LUMA window is open, it starts `luma.exe --auto`.
  - It reacts only to a new client start, so a window you closed yourself stays closed until the next start.
- **Closing:** the window closes once the client it saw has been gone for 5 seconds (estimated). Short restarts while patching don't close it.
- **One at a time:** one helper and one window, guarded by named locks.
- **Off switch:** Einstellungen → "Starten & Beenden". Turning it off removes the autostart entry, and the helper stops within 5 seconds.

## Accepting matches automatically
- In the "ReadyCheck" phase the app accepts the match **once**, with an optional delay of 0–8 s.
- If you have already declined (`playerResponse` ≠ `None`), it never accepts.

## Runes and summoner spells
- **Source:** Riot's own recommendation for champion, role and map (`/lol-perks/v1/recommended-pages/...`).
- **When:** only once the champion is fixed (locked in, or 1 s stable in ARAM). While you hover a champion you only see a preview.
- **Rune pages:** the app creates its own page (prefix "LUMA: ", at most 25 characters) and deletes only its own earlier pages (also older ones named "Rift: " or "BlitzClone: "). If there is no free slot, it only replaces your current page when you turn that on in the settings.
- **Spells:** Flash is placed on D or F, as chosen in the settings.

## Items
- **Data:**
  - real games: your own, plus the last games of every teammate and opponent the app loads;
  - your LUMA build data;
  - for ARAM: Mayhem, the community server's statistics if configured (read only).
- **Calculation, adopted from LUMA:**
  - only finished items (at least 900 gold) and boots count;
  - score = games × (0.75 + 0.5 × (wins + 2.5)/(games + 5));
  - the core build is the 3 best items, ordered by average purchase position, plus the best boots and 3 situational items;
  - with fewer than 3 games on your champion, games on similar champions are mixed in, and the champion's own games count three times.
- **Writing:**
  - Shop "Recommended" page (as Blitz does): file `!!!luma-<Champion>.json` (older `!!!rift-` files are removed) in `Config/Global/Recommended`, sortrank 1,000,000,000;
  - alternatively an item set in the client (as LUMA does).
- If there is no data yet at lock-in, the item build is added as soon as data arrives during champion select.
- **Build styles (from 3.2.9;** person: "die items sind teilweise auch nicht logisch und füge eine build option hinzu wenn ich zb einen champ nur ap bauen will und nicht ad oder nur ad und nicht ap oder full crit usw … aber mir soll immer noch das standard angezeigt werden"):
  - Item values come from Data Dragon `item.json` (`stats`: FlatMagicDamageMod, FlatPhysicalDamageMod, FlatCritChanceMod, PercentAttackSpeedMod, FlatHPPoolMod, FlatArmorMod, FlatSpellBlockMod; tags SpellDamage and Damage for items that give the value without a stat, e.g. Sterak's Gage).
  - Every recorded build (finished items without boots, at least 2) gets one style: Crit (≥ 2 crit items), Tank (≥ 3 items with only health/armour/magic resist, or ≥ 2 and more than AP and AD items), On-Hit (≥ 2 attack-speed items without crit and at least half of the build), AP (≥ 2 ability-power items, at least as many as AD items), AD (≥ 2 attack-damage items without crit), otherwise the larger of AP/AD. Thresholds estimated.
  - From community statistics (only item totals, no single builds) a style's games are estimated as the games of its second most bought signature item (a build has at least two).
  - Standard = the style with the most games on the champion (including similar champions when those are mixed in). Other styles are offered when they have at least 3 games (weighted) and at least 8 % of the champion's games (both estimated).
  - A build in a style uses only the games of that style and only items that fit it: AP leaves out attack-damage and crit items; AD leaves out ability-power and crit items; Crit leaves out ability-power items; On-Hit leaves out crit items and ability-power items without attack speed; Tank leaves out attack-damage and crit items and ability-power items without defence. Boots always fit. This also makes the standard build consistent (no AP and AD items together).
  - Build card: chips "BUILD-STIL" (style, win rate; the standard with a gold ring and "Standard"), the chosen one lit in indigo. A click chooses it per champion (saved in the settings as `build_styles`, not in demo or test images); if the build was already set, the item set is written again ("… (Stil AP)") and the log says so. While another style is chosen, a small row shows the standard core with "Zurück zum Standard". The tier list's champion detail has the same chips. A style without games on the champion falls back to the standard.
  - Self-test: every champion with several styles (up to 12) gets a standard build and every other style a build whose core and situational items all fit; then a style is chosen for the set build (in the demo, a build with several styles is set in memory if the own champion has only one) → plan in that style, items written again, 2 chips and the standard row drawn, back to standard.

## Live page: overview first (like the old LUMA)
- Runes & spells card (Summoner's Rift only): keystone large, the other runes with icon and name, then "STATUSWERTE" (stat shards) as names, because Data Dragon has no pictures for them (before 3.2.1 they showed as two-letter placeholders), then the summoner spells. The source ("Riot-Empfehlung") is translated too.
- Test images: `LUMA_SHOT_MODE=sr` (Ranked Solo/Duo on the Rift) or `aram` (plain ARAM) switches the simulated game; without it the game is ARAM: Mayhem. On 6 Dec 2026: Rift shows runes & spells next to the build, plain ARAM shows only the build (no runes), Mayhem shows augments next to the build (`shots/live-sr.png`, `live-aram.png`, `live-de.png`).
Person's request (picture 18 of the old LUMA): build and runes first, then the players; only the build that matters per mode; no runes for ARAM.
- **Order:** champion select and in game show the overview at the top, then "Dein Team" and "Gegner". The self-test checks that the overview is drawn before the first player row at 1520 × 940, 1360 × 820 and 980 × 620.
- **Banner** (104 px high): champion icon (64 px), "DU SPIELST", champion name, chips for the mode (ARAM: Mayhem, ARAM, Arena, Kluft der Beschwörer), the role (Kluft only) and the build state (automatically set / preview / about to be set / "Empfehlung für dieses Spiel" when LUMA only opened during the game); summoner spells and "Jetzt setzen" on the right. The champion's splash from Data Dragon (`cdn/img/champion/splash/<Id>_0.jpg`) fills the right 68 %, cropped to the banner around the upper third and fading into the card to the left.
- **What sits next to the build, per mode group** (`builds::mode_group`):
  - ARAM: Mayhem (KIWI) → "Beste Augmente für <Champion> · ARAM: Mayhem": three columns Prismatisch, Gold, Silber with up to 5 augments each (icon, name, games, win rate, score badge) from 600 px card width; narrower: rarities below each other, 2 augments per row (up to 4 per rarity); "Alle Augmente ›" opens the Augmente page;
  - Summoner's Rift (SR) → "Runen & Zauber": both trees, keystone and runes with names, shards, summoner spells;
  - plain ARAM and Arena → no runes card (runes are still set automatically if that setting is on; only the display is left out).
- **"Empfohlener Build":** core items numbered 1–3 in buy order with arrows, names below the pictures (wrapped, never squeezed letter by letter) and win rate; "DANACH / SITUATIV" and "STIEFEL" as tiles with picture, name (shortened with … if needed) and win rate; footer "<n> Spiele auf <Champion>".
- From 760 px content width the two cards stand side by side (build 46 %), narrower the build comes first.
- If there is no build yet in a running game (LUMA opened late), the recommendation for your champion is planned once from the roster and only shown.
- Augment chips elsewhere (tier list) have a fixed width of up to 176 px and shorten long names with "…" instead of breaking them letter by letter (picture 19).

## Teammates and statistics
- In champion select (your team) and in the game (all 10 players), the app loads for each player:
  - rank (Solo/Duo, Flex);
  - the last 20 games (setting: 10–50) with win rate, KDA and games on the current champion;
  - mastery points;
  - win and loss streaks.
- Remakes (games under 300 s) don't count.
- "Main" means at least 200,000 mastery points.
- Next to each name: the summoner level in small grey text ("Lv 365"), then rank and LP below (picture 20).
- In game the roster is read again every 15 s until all 10 players are there (at game start the client sometimes lists only 9, picture 21). Names come from the roster, from champion select, from the loaded statistics or from the Live Client API (matched by Riot ID or champion); a player still missing is looked up by Riot ID. Before, players without a name showed as "…" (picture 22).
- Up to 5 statistics are loaded at the same time (was 3).
- Click a player to see their details (rank, most-played champions, last games with items) in the same window, with no browser.
- **Player search in the app** (as in Blitz's search bar):
  - the "Spieler suchen" page (Ctrl+K jumps there and puts the cursor in the field);
  - a Riot ID without `#TAG` gets the tag of your region (euw1 → EUW, eun1 → EUNE);
  - the last 8 searches are kept as buttons;
  - lookup goes through the client (`/lol-summoner/v1/summoners?name=`, then `/lol-summoner/v1/alias/lookup`); no API key is needed.
- **Whole game** (as Blitz's game view): click a game in a profile to see both teams with all ten players, loaded from `/lol-match-history/v1/games/{id}`:
  - champion, level, summoner spells, items, K/D/A with KDA, CS, kill participation ((kills + assists) / team kills) and damage to champions, with a bar relative to the highest damage in the game;
  - team totals: kills, gold, damage;
  - clicking a name opens that player's profile in the app.

## Parties: who plays together (from 3.2.6)

- Person's request: "füge noch eine info hinzu wenn welche zusammen spielen. also das man sieht wer aus dem team oder gegner in einer party ist".
- Own team: when the queue starts (Matchmaking, ready check, champion select, game start, in game) LUMA reads the own lobby (`GET /lol-lobby/v2/lobby`, `members[].puuid`). Everyone in it plays with you. Cleared when you leave the lobby (phase "None") or are back in "Lobby".
- Everyone else (and the own team too): two players of the same team count as playing together when their loaded recent games (match history, usually the newest 20) contain at least 2 games with the same game id and the same team id. One shared game can be chance (estimated threshold 2, `party::MIN_SHARED_GAMES`). Players linked through a third player form one party (Duo, Trio, "Party ×4/×5").
- Display on the Live page (champion select and in game): each party gets its own colour (cyan, pink, lime, orange; gold stays yours) – a coloured edge on the right of the player row, a thin coloured frame and a chip "Duo"/"Trio"/"Party ×N" with a chain-link sign as the first hint at the right (then at most one other hint). Hovering the row lists the mates and why: "in deiner Lobby", "N gemeinsame Spiele im selben Team" or "über die Party verbunden". Enemy parties continue the colour count, so no enemy party has your team's colour.
- Limits: in ranked champion select the names (and puuids) of teammates can be hidden, then only the lobby is known; enemies are only known in game. A party that has not played together recently (or players whose statistics did not load) is not detected.
- Demo: you + "Bergziege" (lobby), "Nachtfalke" + "Kaffeesatz" (duo from shared games) and three enemies (trio). Self-test: "Partys: markierte Zeilen 7, Spieler 7, Gruppen 3".

## After the game, people you know, notifications, form (from 3.2.7)

- Person's request: "setze alle punkte außer punkt 5 um" – points 1–4 of LUMA's own suggestion list (post-game summary, "Kennst du schon", Windows notification with sound, form curve and last 20). Point 5 (champion suggestions) was left out on purpose.
- **Letztes Spiel card** (`extras.rs`, `last_game_card`): your newest game that is not a remake. Shows result (blue win / red loss with a soft gradient), champion, queue, duration, how long ago, K/D/A with KDA, CS per minute, damage per minute and gold per minute. Each value is compared with the average of up to 30 of your other games (estimated window) and marked ▲ (better) or ▼ (worse); a line sums it up ("Besser als dein Schnitt in 3 von 4 Werten"). For Solo/Duo games the LP change is the difference between the last LP point recorded before the game ended and the first point recorded up to 3 hours later (estimated window; needs LUMA's own LP history, so it is missing when no point was recorded). Shown on your own profile (Übersicht, above "Heute"); from 3.2.8 no longer on the Live page. The four values carry small line icons (sword = KDA, minion helmet = CS, lightning = damage, coin = gold) and count up within the usual fade-in.
- **Kennst du schon** (`extras.rs`, `known_players`): LUMA looks through the whole games of your own newest 20 games (the same ones the profile loads, `PROFILE_DETAIL_GAMES`) and counts for every other player how often they were on your team ("mit dir") or on the other team ("gegen dich"), with wins. In champion select and in game the third line of a player row shows the champion followed by "· 3× mit dir" / "· 1× gegen dich" / "· 2× mit, 1× gegen dich" in teal; the row tooltip adds "3× in deinem Team (2 davon gewonnen)" and "1× gegen dich (1 davon hast du gewonnen)". Players hidden by ranked champion select (no puuid) are not matched. LUMA asks for your own whole games once when a game starts if they are not loaded yet.
- **Windows notifications** (`notify.rs`): when the ready check pops ("Spiel gefunden!", louder sound `Notification.Reminder`, taskbar button flashes) and when the build is set ("Build gesetzt ✓", normal sound `Notification.Default`). Only when "Windows-Meldungen" is on (default on) and the LUMA window is not the active window. LUMA registers itself for this under `HKEY_CURRENT_USER\Software\Classes\AppUserModelId\LUMA.Companion` (display name "LUMA", icon `notify-icon.png` in the settings folder); uninstalling removes that key. If Windows does not allow notifications (Windows Settings → System → Notifications turned off for all apps, value `ToastEnabled` = 0) or showing fails, LUMA plays the Windows notification sound instead, and Einstellungen shows a hint with a button to Windows' notification settings. Checked on this PC (7 Dec 2026, `--notify-test`): Windows accepted the notification, but notifications are turned off for all apps here ("für alle Apps ausgeschaltet"), so it was not visible; the sound fallback was used. In the demo and the self-test notifications are only counted (self-test: "Windows-Meldungen 3").
- **Form** (profile, Übersicht, after Champion-Leistung; `form_section`): "Letzte 10: x %" (win rate of your newest 10 counted games) with "▲ +d Pkt. vs. Schnitt" against the win rate of all loaded games; a form curve where each point is the win rate of the 10 games up to it (oldest left, newest right, dashed 50 % line, end label); "LETZTE 20": your newest 20 results as squares, blue S (win) and red N (loss), oldest first, hover for champion, K/D/A and date. Modelled on the old LUMA's Stats page (reference picture 6: "Form · last 10", "Form curve", "Last 20 results").

## Profile page ("Mein Profil", also used for searched players)
Modelled on the functions of Blitz's and OP.GG's profile pages (reference pictures 2–5), not their look. All data comes from your own League client.
- **Header:** profile icon with level, Riot ID, region, rank and streak; "Aktualisieren" reloads everything.
- **Games:** one request for the newest 20 games. Checked against the real client (6 Dec 2026): it always answers with the newest 20 and ignores `begIndex`/`endIndex` (also for `current-summoner` and larger ranges), so asking for more only cost time. Your own games are therefore kept in `%APPDATA%\LUMA Companion\games\<number>.json` (file name made from your account id, at most 300 games, newest first, each game once); your profile shows the newest 20 plus all older ones LUMA has seen. Other players show the newest 20.
- **Whole games:** the first 20 games are loaded one after another as whole games (`/lol-match-history/v1/games/{id}`, all ten players). "Weitere Spiele anzeigen" loads the next 15.
- **Übersicht:**
  - Solo/Duo and Flex with a drawn crest (LUMA's own drawing, no Riot emblem), LP bar (LP of 100), "Noch X LP bis …", win rate and W–L;
  - small LP history line;
  - champion performance: top 5 champions with games, mastery, KDA, win rate and a win-rate bar;
  - "Zuletzt zusammen gespielt": players on your team in at least 2 of the loaded whole games, with games together and win rate; a click opens their profile;
  - activity: games per weekday and hour (local time from the Windows time zone), plus the busiest 6-hour block;
  - summary of the last games: win-rate ring, average K/D/A, KDA = (K + A) / max(D, 1), kill participation = (K + A) / team kills (average over the loaded whole games), CS per minute (Summoner's Rift only);
  - preferred role: share of Summoner's Rift games per role, from the client's `timeline.lane` / `timeline.role` (TOP, JUNGLE, MIDDLE, BOTTOM + DUO_CARRY = ADC, BOTTOM + DUO_SUPPORT = Support);
  - play style: share of games per champion class (first Data Dragon tag: Kämpfer, Magier, Assassine, Tank, Schütze, Unterstützer);
  - game history grouped by day (Heute, Gestern, date) with W–L and KDA per day. Each card shows result, queue, time, duration, champion with level, spells, K/D/A, KDA, kill participation, CS (per minute), gold and damage per minute, items and, once loaded, all ten players (click a name to open the profile). A click on the card opens the full scoreboard.
- **Champion-Pool:** role cards (All, Top, Jungle, Mid, ADC, Support with games, W–L, win rate) filter a grid of champion cards with win rate, W–L, KDA, average K/D/A, CS per minute and mastery.
- **LP-Verlauf:** the League client keeps no LP history. LUMA records your Solo/Duo rank each time your own profile is loaded, in `%APPDATA%\LUMA Companion\lp_history.json` (per account, at most 500 points, a new point only when tier, division, LP or the number of games changed). The page shows a chart with tier lines and dates (point details when hovering), highest and lowest rank, the change, and the last 10 changes. Rank is one number: 400 per tier (Iron = 0 … Diamond = 2400), 100 per division (IV = 0 … I = 300) plus LP; from Master on 2800 + LP. In the self-test the history is invented and not saved.
- "Aktualisieren" reloads rank, games and mastery in the background. The old statistics stay on screen; the button's arrow turns, a thin bar runs along the profile header, and a green tick shows for 2 s when done. Below the button: when it was last loaded. A failed refresh keeps the old data and writes a line in the log.

## Version and program file
- Version 3.2.9 (from `Cargo.toml`); it is shown in the window title ("LUMA 3.2.9 – League Utility & Match Assistant"), in the sidebar, under Einstellungen and in the installer (which reads the same `Cargo.toml`).
- The program file carries the LUMA symbol and Windows version details (product name LUMA, version 3.2.9, description), written by `build.rs`.

## Updates (from 3.2.0)
- Every program file from 3.2.0 on carries a version mark in its bytes (`LUMA-BUILD-MARK:<version>;`, `update.rs` BUILD_MARK); the installer carries a second one (`LUMA-SETUP-MARK:<version>;`). LUMA reads a candidate's version from these marks without starting it. Older files (3.1.0 and before) have no mark and are refused with a clear message.
- Einstellungen → "Updates": the installed version, an update source and "Jetzt prüfen". The source can be a folder (for example a OneDrive, Dropbox or network folder shared with friends), a web address (http/https, downloaded with ureq) or one file. In a folder LUMA looks at every `.exe`, takes the highest version and prefers the program file over the installer when both have the same version. Files over 200 MB or without "MZ" at the start are refused.
- GitHub (default from 3.2.3): with an empty update source LUMA checks the newest release of the private GitHub repository `MrLosterino/luma` (`https://api.github.com/repos/MrLosterino/luma/releases/latest`). The version is the release tag (`v3.2.3` → 3.2.3); the file (LUMA.exe, else LUMA-Setup.exe) is only downloaded when it is newer, and its version mark is checked like any other update file. A source `github:owner/name` or `https://github.com/owner/name` uses another repository. Because the repository is private, LUMA asks GitHub without login first and, on 404, again with this PC's GitHub login (`GH_TOKEN`/`GITHUB_TOKEN`, else `gh auth token`). The key is only sent to api.github.com for that request; the download server GitHub redirects to gets no key. It is never saved, shown or logged. Without a GitHub login on a PC the card says "bei einem privaten Repository auf diesem PC mit GitHub anmelden (gh auth login)". If the repository is made public later, no login is needed.
- Publishing a new version: raise the version in `Cargo.toml`, then run `github-release.cmd`: it builds (`exe-bauen.cmd`), commits and pushes the code, and creates the release `v<version>` with `LUMA.exe`, `LUMA-Setup.exe` and `So-funktionieren-Updates.txt`. It refuses a version that is already on GitHub.
- "Beim Start nach Updates suchen" (on by default) checks the source once when LUMA opens. A newer version shows a bar above every page ("Update verfügbar: LUMA x (du hast y)") with "Jetzt aktualisieren". A `LUMA.exe` or `LUMA-Setup.exe` dragged into the window is checked the same way.
- Applying: the program bytes are taken from the file (from an installer by running it with `--extract <file>`, which only writes the LUMA.exe it carries and installs nothing), their mark must match the expected version, then they are written next to the running file, the running file is renamed to `luma.old-<time>.exe` (Windows allows renaming a running program) and the new one takes its name. If the Apps entry's folder is this folder, its `DisplayVersion` is set to the new version. Then "Neu starten": the new LUMA is started with `--after-update` and waits up to 20 s for the old window to close. Leftover `luma.old-*.exe` files and the download folder `%TEMP%\luma-update` are deleted on the next normal start.
- An open LUMA window (from 3.2.2) also looks every 2 s for `update.stamp`; if another program (the installer) renewed LUMA after the window opened, it offers "Neu starten", or closes itself when `update.restart` asks for it.
- The background helper (`--watch`) looks every 5 s for `update.stamp` in the settings folder; when an update was applied after it started, it starts the new helper (`--watch --after-update`) and ends itself, so the "open and close with League" helper is renewed too.
- "Diese Version für andere bereitstellen" copies the running LUMA as `LUMA.exe` into the update folder (only when the source is a folder and it does not already hold the same or a newer version). Everyone who uses that folder as their update source then finds it. So you can update your own installations, or others update theirs from your folder.
- Check: `--update-apply-test <source> <report.json>` applies an update to a copy of LUMA in the temp folder only (never the Apps entry, no stamp). On 6 Dec 2026, with the 3.2.0 release copy: a program file marked 3.2.9 was applied (new file 3.2.9, old one put aside), and an installer marked 3.2.8 was unpacked with `--extract` and applied. The self-test's "act" part checks marks, version order, finding the best file in a folder and replacing a file in a temp folder.

## Self-check (Log page)
- Some things only show with the real League client. LUMA now notes for 7 points whether they worked: opens with League, closes with League, auto ban/pick hovers, auto ban locks, auto pick locks, players in ranked champion select, roles from Summoner's Rift games. Stored in `%APPDATA%\LUMA Companion\checks.json` with only result, a short detail, time and count (no names). A success is kept even if a later attempt fails.
- The Log page shows the list: ✓ worked (with when and what), ✗ failed, ○ not seen yet. Only normal runs and the background helper write it; test runs never do.

## Languages
- Einstellungen → "Sprache": Deutsch or English (`language` in settings.json). It applies at once. Without a saved choice LUMA follows the Windows display language (`GetUserDefaultUILanguage`: German → Deutsch, anything else → English).
- Every visible text goes through one translation step when it is drawn. German is the original; English comes from `src/i18n_en.tsv` (German, tab, English). Lines with `{}` are patterns: the part at `{}` (numbers, names) is kept and translated again on its own ("12 Spiele" → "12 games"). Unknown texts (names) stay as they are. Results are cached; the cache is emptied when the language changes.
- Combined texts are split at " · " and each part is translated ("Garen · Sieg · 9/6/15" → "Garen · Victory · 9/6/15"); patterns may nest up to 8 levels. A placeholder may start with a letter like "–" or "ä" (before, "Phase: – → Im Spiel" stayed German).
- Rank names follow the language (Smaragd → Emerald, Diamant → Diamond, Meister → Master …), also in "78 LP to Emerald II". Drop-down choices in Einstellungen (Flash key, kind of item build) and the "So entsteht dein Build" lines are translated too.
- Check: with `LUMA_I18N_MISSES=<file>` every drawn text that looks German and has no English line is written to that file. On 6 Dec 2026 all pages, the three profile tabs and the self-test in English left it empty.
- The installer has its own DE/EN switch at the top right and starts in the Windows display language (`LUMA_SETUP_LANG=en` for test images). The question and message when uninstalling follow LUMA's language.
- Names from Riot follow the language: Data Dragon `de_DE` / `en_US` (English in its own cache folder), CommunityDragon augments `de_de` / `default`, TFT `de_de` / `en_us`, patch notes `de-de` / `en-us`. They are reloaded in the background when the language changes.

## Window
- Opens at 1520 × 940 points (was 1360 × 820), never larger than the screen's work area minus 40 points (`GetSystemMetrics` and the system DPI); minimum 980 × 620.
- The last size is remembered (`window_size` in settings.json), saved once it has not changed for 1 s.
- Content follows the window: overview cards and team columns share the width; the profile's left column is 30 % of the width (330–440 px).
- `dist\LUMA.exe` is a single file that only needs Windows (no extra DLLs): copy it to another computer and start it. `exe-bauen.cmd` builds it again.

## Installer
- `LUMA-Setup.exe` (built from `installer/`) carries LUMA.exe inside it. Default folder `%LOCALAPPDATA%\Programs\LUMA` (per user, no admin rights); an existing installation's folder is used again.
- Steps: put `LUMA.exe` in the folder (a running old copy is renamed to `LUMA.old-<time>.exe` and cleaned up next time), Start menu and desktop shortcut `LUMA.lnk`, the Apps entry `HKCU\…\Uninstall\LUMA` (name, version, icon, folder, size, uninstall command `LUMA.exe --uninstall`). If the "mit League öffnen" helper is set up, it is pointed to the new LUMA.
- `LUMA.exe --uninstall` asks once, stops LUMA copies running from the same file, removes the autostart entry, the shortcuts that point to it and the Apps entry, and deletes the program folder about 2 seconds later, but only if it runs from the folder the installer recorded. `%APPDATA%\LUMA Companion` (settings, statistics, LP history) stays.
- Since 3.2.2 the installer has an "Update-Ordner (freiwillig)" card: a folder (or web address) LUMA should look in for new versions. It is filled with the folder LUMA already uses (`update_source` in settings.json), otherwise with the setup file's own folder when that is a shared folder (path with OneDrive, Dropbox, Google Drive or iCloud, or a network path `\\…`); "Ordner dieser Setup-Datei" fills it by hand. The installer writes it to `%APPDATA%\LUMA Companion\update-source.txt`; LUMA takes it over into its settings on the next normal start and deletes the file.
- "Diese Version dort für andere bereitstellen" (only for an existing folder) copies the setup file itself as `LUMA-Setup.exe` into that folder, unless the same or a newer setup is already there (read from its version mark). Friends can install from it, and every LUMA with that folder as source finds it as an update.
- When LUMA is already installed with another version, the header shows "Update 3.2.1 → 3.2.2" and the button says "Aktualisieren".
- After installing, the installer writes `update.stamp` (time and path of the new LUMA.exe) into LUMA's settings folder: a running background helper starts the new helper and ends itself; an open LUMA window shows "LUMA x ist eingespielt – Neu starten". With "LUMA danach starten" it also writes `update.restart`: an open LUMA 3.2.2 window closes itself and the new LUMA (started with `--after-update`) opens as soon as the old one is gone (it waits up to 20 s). Windows of LUMA before 3.2.2 don't know this and stay open.
- The finished page explains how new versions arrive ("So kommen neue Versionen").
- Test options: `--test-dir <folder>` only places the program file, `--screenshot <png>` (with `LUMA_SETUP_SHOT=done` for the finished page, `LUMA_SETUP_LANG=en` for English), `--silent` installs with the defaults.
- `--test-full <folder>` installs into `<folder>\LUMA` with shortcuts in `<folder>\Desktop` and `<folder>\Startmenue` and the Apps entry under `HKCU\Software\LUMA-Setup-Test\Uninstall\LUMA` (never the real one; the autostart entry is not touched), checks file, shortcut targets and registry values, runs the installed `LUMA.exe --uninstall-test` (which only accepts keys under `LUMA-Setup-Test`), checks that shortcuts, entry and folder are gone and that autostart is unchanged, deletes the test key and writes `report.txt`. Since 3.2.2 it also passes `<folder>\Updates` as update folder with "bereitstellen" on and uses `<folder>\Daten` as LUMA's settings folder, and checks: update folder handed to LUMA, `LUMA-Setup.exe` in the update folder equal to the setup with its version mark, a second "bereitstellen" leaves it alone, `update.stamp` names the new LUMA.exe, no `update.restart` without "LUMA danach starten". Result on 6 Dec 2026 with 3.2.2: all 16 checks OK (`shots/installer-test-full.txt`).
- GitHub update test on 6 Dec 2026: a copy of LUMA 3.2.3 in a temp folder pretending to be 3.2.2 (`LUMA_TEST_AS_VERSION`, only honoured by `--update-apply-test`) with an empty source found release v3.2.3 in the private repository through the PC's GitHub login, downloaded it and applied it (`shots/update-e2e-github.json`).
- Bug fixed in 3.2.5 (person: "luma findet die neue version nicht", screenshot showing "Suche nach Updates …" in 3.2.3): from 3.2.0 to 3.2.4 the in-app check never started. `check`, `check_file` and `apply` set the status to "Prüfen"/"Einspielen" before handing the work to the background, and the background step refused to start because it saw that very status as "already running". So the start check, "Jetzt prüfen", a dragged-in file and "Jetzt aktualisieren" all stayed on their waiting text forever. Earlier tests (`--update-apply-test`, the self-test) called the checking functions directly and missed it. Now the background step sets the status itself. The self-test now also goes through the button path: "Knopf „Jetzt prüfen“ findet es true, gezogene Datei erkannt true".
- Because of that bug, LUMA 3.2.0–3.2.4 cannot update themselves: install 3.2.5 once with `LUMA-Setup.exe` from the GitHub release (it updates the installed LUMA and closes an open window). From 3.2.5 on, updates are found inside LUMA.
- Real update test on 6 Dec 2026: a copy of the released LUMA 3.2.1 in a temp folder, with a folder holding the new `LUMA-Setup.exe` 3.2.2 as source (`--update-apply-test`): found as installer 3.2.2, unpacked with `--extract`, applied, file version afterwards 3.2.2, old file put aside (`shots/update-e2e-3.2.1-to-3.2.2.json`).

## Look and animations
- Colours (from 3.2.9, "Glas"; person: "passe das design noch weiter an orientiere dich an dem glas design von apple so das es nicht nach ki aussieht"): neutral graphite surfaces modelled on Apple's dark system colours (background #0b0b0f, cards #1c1c21, raised #28282e, text #f5f5f7, secondary #c8c8d0, muted #8e8e97) instead of blue-tinted ones, a calmer LUMA indigo (#6e6af0, from the symbol's gradient #5878ff → #b054f6) instead of neon violet (#8c5cff until 3.2.8), and signal colours green #30d158, red #ff453a, blue #0a84ff, turquoise #40c8e0. Exact values estimated.
- Glass: cards are translucent (#1d1d22 at 69 % cover, estimated) over a still colour background of three large soft spots (indigo top left, turquoise right, blue at the bottom; 34/12/11 of 255 at the centre, estimated) and a faint indigo spot in the sidebar; 16 px corners, a 1 px white hairline at 7 % and a light edge along the top (white 15 % in the middle, fading to the corners), a soft shadow (30 px blur, 35 %). egui cannot blur what lies behind, so the frosted look comes from translucency over soft colour. Tier rows are neutral glass with a 3 px coloured edge instead of tinted bands.
- Augment rows (from 3.2.9): slide in from 14 px left one after another (0.035 s apart before the usual shortening), the score counts up, pointing lifts the row 1.5 px, lightens it and shows an edge in its rarity colour (0.12 s). The fade-in is tied to the place in the list, so a new augment that moves in with new data does not fade in again.
- Build style chips fade in one after another; the chosen one lights up within 0.18 s and the items fade and slide in from 18 px right when you choose a style (not when only new data arrives).
- Text is 12 % larger than before (person: easier to read without moving things): the main font is scaled once (`FONT_SCALE` 1.12 in `setup_style`), so every size grows by the same factor and the order of cards, columns and rows stays the same. Long augment and item names are shortened with "…" where the space is fixed.
- Texts that are too long for their place (picture 24, window 1274 × 720 with two team columns): augment, item and rune names and the hint chips ("3 Siege in Folge", "KDA 5.0") are first written smaller, down to 80 % of their size (`fit_label`, `FIT_MIN`), and only then shortened with "…" (full text as tooltip) or, for chips, left out.
- Player names: the level ("Lv 299") always stays visible. A name that does not fit is written smaller first, then shown without its "#tag" (full Riot ID as tooltip), and only then shortened. The name column gets the width the number columns leave (minus 96 px for the hint chips), 110–240 px, the same in every row, so the number columns stand under each other.
- "Dein Team" / "Gegner" and the kill count have a gap again ("Dein Team19 Kills" before).
- Test images: `LUMA_SHOT_SIZE=1274x720` sets the window size, `LUMA_SHOT_PLAYERS=640` scrolls the Live page down to the players and keeps the side panel closed; one demo player has a long Riot ID ("Wolkenkratzer999#5420").
- Animations are short (person's request: they lagged and took too long): every fade-in lasts at most 0.24 s (0.6 × the old value, at least 0.08 s), and items wait at most 0.15 s for their turn (half the old stagger); counting numbers follow within 0.25 s. Release frame times in the self-test: 0.1–1.4 ms per page.
- Short notifications (from 3.2.4): every new success or error line of the log ("✓ …" / "✗ …", e.g. rune page, summoner spells, item set, auto ban/pick) and "Spiel automatisch angenommen." also appear as a small card at the bottom right: green tick or red cross, text in the chosen language, a coloured edge. It slides in from the right within 0.28 s, stays about 4.2 s in total and fades out over the last 0.45 s; at most 3 at once (newest at the bottom). Only lines that arrive after the window opened are shown. Values: durations estimated (chosen for readability). Test images show them only with `LUMA_SHOT_TOAST=1` (then, because the demo game is already running, with two example lines "Item-Set …" and "Zauber gesetzt …").
- Loading players (from 3.2.4): instead of the text "lädt Statistik …" a player row shows two softly shimmering placeholder bars where rank and champion will appear.
- Champion banner (from 3.2.4): when it first appears, the splash slides in from 36 px to the right and the text rises from 6 px below while fading in (same 0.24 s as other fade-ins).
- Pages fade and slide in; cards, rows and game cards appear one after another; numbers count up; bars, rings and the LP line grow; hovered cards lift with a shadow; the active menu item has a sliding marker; tabs have a sliding underline; status and connection dots pulse.

## Performance

- Animations that show something is happening (searching for a game, game found, loading bars, the refresh button, shimmering placeholders, notifications sliding) draw at about 30 frames per second (33 ms), also while another window (for example League) is in front (person, earlier: "die animationen laggen solang man nicht aktiv reingetabet hat").
- Pure decoration (from 3.2.4: the pulsing connection dot and status pill, the slow breathing of the idle status field, the pulsing ring at the end of the LP chart) only runs while the LUMA window is active. While League or another window is in front it stands still in a calm position, so it neither stutters nor makes LUMA draw 30 frames per second the whole game. Before 3.2.4 the always-pulsing connection dot kept LUMA drawing at ~30 frames per second all the time, even in game.
- Self-test check: 10 frames with the window inactive make 0 decoration repaint requests, 10 frames active make 20 (`DECOR_REPAINTS`; result "Zier-Neuzeichnen im Hintergrund/aktiv [0, 20]"). A test line "✓ Selbsttest: Kurzmeldung" shows 1 notification, 6 s later none.
- Notifications ask for a new frame only while they move; while standing still they wake LUMA once, when they start to fade.
- Only a minimized LUMA stops drawing; then one safety frame per second.
- "Heute" card (own account only, shown only when a game was played today, local time):
  - games of today from the own history (`created_ms` on today's local date), oldest first; wins, win rate, KDA (kills+assists)/deaths, minutes played;
  - LP: newest Solo/Duo LP point of today minus the last point before today (or the first of today), and only when at least one game today was Solo/Duo (queue 420); rank changes count, because the score is 400 per tier + 100 per division + LP;
  - form row: up to 12 newest games as champion icons with a blue (win) or red (loss) line, "+N" when there are more;
  - a break suggestion after 3 losses in a row at the end of the day (estimated threshold);
  - shown above the profile overview (until 3.2.7 also on the Live page while idle).
- Start page (Live page outside champion select and game, from 3.2.8; person: "passe die startseite an. da ist zu viel auf einmal. entferne die übersicht der letzten spiele … \"last game\" soll ebenfalls weg. einfach nur status und welches profil", picture-26): the status card (Bereit / Suche nach einem Spiel / Spiel gefunden / Spielende) and the profile header of the signed-in account (icon with level, Riot ID, region, level, rank, streak, "Aktualisieren"), then the link "Spiele, Form und Statistik auf „Mein Profil“ ›". No game list, no "Letztes Spiel", no "Heute". While the own statistics load, the usual loading line shows instead of the header. Self-test: `idle_profile` drawn in the Lobby phase. Test image: `LUMA_SHOT_IDLE=1` starts the demo in the Lobby (slow clock) instead of in game.
- Line icons (`glyphs.rs`, from 3.2.8): LUMA draws its own icons with lines 1.5 px wide at 16 px (Live, Spieler suchen, Mein Profil, Runen & Items, Pick & Ban, Tier-Liste, Augmente, TFT-Items, News, Einstellungen, Protokoll; plus KDA, CS, damage and gold), modelled on the thin outline icons of the old LUMA (reference picture 6), no emoji and no brand logos. Hover (0.15 s): magnifier tilts 17°, gear turns 45°, Live waves open, profile head lifts, shield grows 10 %, ban line turns 90°, tier bars grow one after another, gem sparkles, hexagon turns 30°, news and log lines move. The newly chosen page's icon grows up to 18 % and back within 0.12 s. Values: angles and sizes estimated (chosen to be visible but calm). Self-test: one drawn icon per sidebar entry plus Einstellungen and Protokoll ("Symbole Seitenleiste [7, 11, 7]"), 4 value icons on "Letztes Spiel".
- Sidebar (person's request: tidy and foldable, only the most important items):
  - main entries: Live, Spieler suchen, Mein Profil, Runen & Items, Pick & Ban;
  - the "Meta" group (Tier-Liste, Augmente, TFT-Items, News) is folded by default and shows a "4" badge; it opens and closes with a 0.22 s height animation, and it stays open while one of its pages is shown;
  - Einstellungen, Protokoll and the fold button are 34 px icons at the bottom, above the connection dot; the Auto-Accept and Runen & Items quick switches moved to Einstellungen only;
  - folded: 64 px wide with icons only (names as tooltips); unfolded: 224 px; 0.2 s width animation; Ctrl+B toggles; both choices are saved in settings.json (`nav_collapsed`, `nav_meta_open`);
  - the Live page uses two team columns only when each column is wider than 500 px, so a row with all values fits (it was 400 px, which cut off rows when the sidebar was folded and the player panel open).
- The logo glow is static; the sidebar connection dot only pulses while a match is being searched, accepted, picked or played.
- Fade-in animations remember what was drawn in the previous frame, not the last 0.6 s. Before, LUMA drew so rarely while idle that every element counted as new when fresh data came in, and the whole page faded in again.
- The log, TFT data and news are shared between the background and the window instead of being copied for every frame; the augment page caches its champion list.
- Statistic and icon workers sleep on a blocking queue until there is work, instead of checking every 40-60 ms.
- Whole games (10 players) are shared, not copied each frame; the profile summary and "played together" list are cached and only recomputed when games or loaded details change.
- Champion, item and rune icons use mipmaps, so small icons look smooth.
- The release program is built with full link-time optimisation (one code unit).

## Meta pages
- **Tier-Liste:** one tab per mode (Kluft, ARAM, ARAM: Mayhem, Arena), role filter on the Kluft, champion search. Each champion's win rate is smoothed toward the mode average with 10 imagined games at that average, so a 2-0 champion doesn't top the list. Champions with fewer than 3 games are left out. Tiers by the smoothed win rate against the mode average: S from +4, A from +1.5, B in between, C to −1.5, D below −4 percentage points. Data: your own games, games of teammates and searched players, your LUMA files and your community server, whichever has more games per champion. The source and the average are shown above the list. A click on a champion shows the item plan (and for Mayhem its best augments).
- **Augmente (ARAM: Mayhem):** champion picker (the champion of your running Mayhem game first, otherwise the most played), then three columns Prismatisch, Gold, Silber with up to 8 augments each, sorted by a win rate smoothed with 4 imagined games (from 3.2.9 toward the augment's rate on similar champions instead of a fixed value, see "Augment data" below). The page says how many whole Mayhem games LUMA has read ("+45 ganze Mayhem-Spiele ausgewertet").
- **Augment data (from 3.2.9;** person: "teilweise sind nur paar augmente da oder keine, verbessere das und das system im allgemeinen", picture-28: Rakan with 2 games and 7 augments):
  - Cause: only the one player whose history LUMA read was counted per game, so rarely played champions had very few augment picks.
  - Whole games: for every player whose statistics load, the newest up to 10 Mayhem games (estimated) that are not remakes are queued; a background worker reads each whole game (`/lol-match-history/v1/games/{id}`) once and records all ten players' items and augments (each game and champion only once, remakes under 300 s left out). At most 400 games per session, 200 ms pause between games (both estimated); saved every 30 new builds. Opening a game on the profile or in the search adds it too. In the demo the worker runs with simulated games and nothing is saved.
  - Score in three steps: the augment's win rate over all champions (smoothed with 10 games at the overall mean) → on similar champions (same first class and the same damage type as for items; smoothed with 6 games toward the overall rate) → on the champion (smoothed with 4 games toward the similar-champion rate). Augments never seen on the champion but with at least 3 games on similar champions are listed with those numbers, marked "≈ 6 Sp. · 67 %" in turquoise; the tooltip shows both. Sources line adds "<n> ähnliche Champions". Values estimated.
  - Known limit: demo builds saved by earlier versions' self-tests (about 213, fixed since 3.2.9 by not saving in the demo) cannot be told apart from real ones, because builds carry no game id. Augment names and pictures come from CommunityDragon (`cherry-augments.json`, Mayhem augments are the `ARAM_` ones), refreshed every 24 h.
- **TFT-Items:** the items of the current TFT set from CommunityDragon (`tft/de_de.json`): a 10 × 10 recipe grid of the components (hover shows what an item does), combined items, emblems (with recipe or "nicht herstellbar"), artefacts and radiant items. Newer sets name components `DA_Component_*`; they are treated as the normal `TFT_Item_*` components. LUMA has no TFT game statistics, because the client's TFT history doesn't list items.
- **News:** the 12 newest German patch notes from leagueoflegends.com, read from the page's own data. The newest opens on the right with sections, changed champions (with their picture), abilities, bullet points and the developers' notes; "Im Browser öffnen" opens the original.

## Pick & Ban
- Off by default. "Automatisch bannen": when your ban turn starts, LUMA picks the first champion of your ban list that is not banned, not picked and not hovered by a teammate (and not your own first pick), hovers it and bans it after the delay.
- "Automatisch wählen": the list for your assigned role first, then "Alle Rollen". The first free champion you own is hovered; with "Champion auch festlegen" it is locked after the delay (default 3 s, up to 10 s). If you pick something else yourself in the meantime, LUMA leaves your choice alone. If someone takes LUMA's champion first, the next one is hovered.
- Lists: order with ‹ ›, remove with ✕, add by typing a name (Enter adds the first hit).

## Testing
- `--self-test <file.json>` runs a simulated client in fast-forward and checks the phase sequence ("move"), the actions ("act") and the display ("hud").
- `--screenshot <file.png>` takes a test image of the in-game view with simulated players. With `LUMA_SHOT_PAGE=profile` (and `LUMA_SHOT_TAB=0/1/2`) it shows the profile page, with `LUMA_SHOT_PAGE=search` the player search, and with `tier`, `augments`, `tft` (tab with `LUMA_SHOT_TAB`), `news` or `pickban` the new pages. `LUMA_SHOT_NAV=collapsed` shows the folded sidebar, and `LUMA_SHOT_NAV=meta` shows the opened Meta group.
- The "hud" check also opens the profile page and checks: at least 20 own games, at least 2 LP points, 20 whole games loaded, at least 7 sections and 10 game cards, champion cards and the LP chart.
- There is no demo mode in the app any more; the simulated client is only used by `--self-test` and `--screenshot`.
- The "hud" check also makes sure nothing fades in again after 8 s without drawing or after new statistics arrive (Live, profile and tier list), and measures the time per frame of each page.
- The "hud" check also checks the sidebar: 5 entries with Meta folded, 9 on a meta page (its group stays open), and 5 icon-only entries when folded.
- `--lcu-check <file.json>` asks the running League client read-only questions (history paging, whole games, Mayhem augments, recommended rune pages) and writes only field names and counts, no names.
- The "hud" check also draws the Live page at three window sizes (overview drawn, above the players, with items) and once in English (rows drawn, sample translations right).
- The "hud" check also draws the Log page (7 self-check rows) and Einstellungen (Updates card). `LUMA_SHOT_UPDATE=found` shows a found update (3.3.0) in test images.
- The "hud" check also draws the five meta pages once each; the "act" check runs auto ban and auto pick against the simulated client (right champion chosen, hovered and locked).
