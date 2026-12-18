# LUMA design system (from 3.7.0)

Night blue, one clear blue accent, champion pictures and quick, springy movement. Began in 3.5.0 with the person's PDF "UI-Libraries-Guide" (one own, written-down style; only the features that are needed). In 3.7.0 the person asked for "ein moderneres ui mit animationen" and "design und kontrast farbe soll blau sein"; this replaced the warm black and orange of 3.5.0.

## Colours
| Use | Value |
|---|---|
| Background / sidebar | `#0a0e17` / `#070a11` |
| Card / raised / pointed at | `#121926` / `#1c2638` / `#26334b` |
| Card over the colour mood | card colour, about 81 % opaque |
| Lines: fine / strong | `#202b3f` / `#34445f` |
| Text: main / second / quiet | `#eef4ff` / `#bac7dc` / `#8392ad` |
| Accent | `#2b6bf3` with white writing |
| Light accent (writing, dots) | `#7fabff` |
| Win / loss / good / gold / extra | `#5cc2ff` / `#f0626b` / `#62d08d` / `#ecc25e` / `#6cc9c4` |

## Type
Barlow Regular and SemiBold for text and values, Barlow Condensed SemiBold for headings and large numbers. Sentence case everywhere, no spaced capitals. All text is scaled by 1.14.

## Shape and spacing
Corners 14 px (cards) and 8 px (everything else); spacing in steps of 4 px; card padding 16 px. Cards have one fine line. A shadow appears only under what is being pointed at.

## Pictures and colour mood
- Headers (profile, champion page, Live banner) carry the champion's splash picture. It runs softly into the card colour, so names and numbers always stand on a calm surface.
- Behind the page lies the same picture, blurred until only its colours are left and tinted blue. It is strongest at the top and gone after 760 px. A setting turns it off.

## Movement
| What | How |
|---|---|
| Page, tab or filter changes | cards rise 26 px and fade in within 0.42 s, the lowest up to 0.18 s later than the top one |
| Markers of the sidebar and tabs | spring; the front edge runs ahead, so the marker stretches on its way |
| Buttons, switches | give way when pressed and spring back |
| Rows, tiles, icons | lift 2 px with a soft shadow, icons grow slightly |
| Charts, rings, bars, numbers | build up once when they appear |
| Splash picture | moves in over 0.8 s, then follows the mouse barely noticeably |
| Colour mood | cross-fades in 0.7 s when the champion changes |
| Search and "Spiel gefunden!" | rings spread from the clock or the tick |

## Rules
1. Solid blue marks what is chosen, switched on or the most important action; white writing on it.
2. Win blue is lighter and leans to cyan, so it is never mistaken for the accent.
3. Other colours carry meaning: win, loss, rank, tier, augment rarity.
4. One show piece: the status panel turns fully blue when a game is found.
5. Movement is short and never blocks a click. If Windows' "animation effects" are off, nothing moves.
6. Purely decorative movement rests while another window is in front.

## UI stack
The guide's libraries are for web pages (React). LUMA is a native program, so their ideas were rebuilt natively; no code was taken over. From 3.6.0 ready-made libraries for native Rust programs do the heavy parts.

| Idea in the guide | In LUMA |
|---|---|
| Sonner | stacked short messages at the bottom right, spread out when pointed at (`src/toasts.rs`) |
| cmdk | quick search with Ctrl+K: pages, champions, players, actions (`src/palette.rs`) |
| NumberFlow | numbers roll to their new value, equal-width digits (`roll` in `src/theme.rs`) |
| BoardUI (tables) | sortable tables for the champion pool and the tier list: `egui_extras` (`src/boards.rs`) |
| BoardUI (charts) | LP history and form curve with axes, pointer and zoom: `egui_plot` (`src/boards.rs`) |
| Animate UI | sliding tabs and folding match details: `egui_animation` (`tabs`, `fold` in `src/theme.rs`) |
| Icon set | one icon family, outline and filled for the active page: Phosphor via `egui-phosphor` (`src/glyphs.rs`) |
| Drag and drop | order of the Pick & Ban lists: `egui_dnd` (`src/pages.rs`) |
| Forgiving search | letters in order, then typos: `nucleo-matcher` and `strsim` (`src/find.rs`) |
| Reduced motion | follows the Windows setting (`src/theme.rs`) |
| Motion (springs, staggered reveal) | own code: springs, reveal, lift, rings (`src/motion.rs`) |
| Left out on purpose | 3D, shaders, scroll effects |
