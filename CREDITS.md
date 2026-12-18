# Sources

- **No original Blitz files are included.** No program code, pictures, logos or texts from Blitz were copied. The name LUMA and its symbol (a dark L with a light square on blue, drawn in code in `icon_art.rs`) are our own. Rank crests are LUMA's own drawings, not Riot emblems.
- Blitz's native module `resources/binaries/blitz_core.node` was decompiled (Deep mode). Its client-detection rules (process search, reading the command line, listening port, 1-second watcher) were rewritten in our own Rust code (`winproc.rs`); no bytes from it are included.
- From Blitz we otherwise only studied *how* it works (its item-file format in `items.js`, how it finds the client connection). These rules were rewritten here.
- Game data and pictures (champions, champion splash pictures in the Live banner, in the profile and champion headers and, strongly blurred, behind the pages, items, runes, summoner spells, profile icons; German or English names) are downloaded at runtime from **Riot Games Data Dragon** (`ddragon.leagueoflegends.com`) and cached on your computer. They belong to Riot Games.
- Runes and summoner spells come from the recommendation of your own League client.
- Item data: your own games and, if present, your own LUMA data (`%APPDATA%\LUMA\item_builds.json`), plus your community server, read only.
- The calculation rules (item score, thresholds, remake limit) were adopted from your own LUMA copy ("Blitz Clone – Überarbeitet 2.0").
- Libraries: eframe/egui (MIT/Apache-2.0), ureq, native-tls, serde, serde_json, image.
- Libraries for the surface (from 3.6.0): egui_extras, egui_plot and egui-phosphor (MIT/Apache-2.0), egui_dnd and egui_animation (MIT), nucleo-matcher (MPL-2.0, used unchanged; source: github.com/helix-editor/nucleo), strsim (MIT).
- Icons: **Phosphor Icons**, Copyright 2023 Phosphor Icons, MIT licence (phosphoricons.com).
- Profile page: the list of functions follows Blitz's and OP.GG's profile pages (reference pictures); layout, colours and drawings are LUMA's own.
- Build tool: `ico` (MIT) writes the program symbol.
- Augment names and pictures and TFT items come from **CommunityDragon** (`raw.communitydragon.org`, a community project that publishes Riot's game files) and are cached on your computer. They belong to Riot Games.
- The News page reads the public German patch notes from **leagueoflegends.com** at runtime and links to the original; nothing is stored beyond the session.
- Tier list and augment pages follow the list of functions of Blitz's tier list and of your own LUMA augment page (reference pictures); their numbers come only from LUMA's own and your community data.
- The installer `LUMA-Setup.exe` is LUMA's own (Rust + egui); shortcuts are made with Windows' own WScript.Shell, the Apps entry with Windows' `reg` tool.
- Typeface: **Barlow** and **Barlow Condensed**, Copyright 2017 The Barlow Project Authors, SIL Open Font License 1.1 (`assets/fonts/OFL.txt`).
- The look follows the person's own PDF "UI-Libraries-Guide". The ideas of Sonner, cmdk and NumberFlow named there (stacked messages, quick search, rolling numbers) were rebuilt in our own Rust code; no code from them is included.
