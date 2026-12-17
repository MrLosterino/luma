# LUMA design system (from 3.5.0)

Follows the person's PDF "UI-Libraries-Guide" (Downloads folder): one own, written-down style; only the features that are needed; one single show piece. The person chose LUMA's dark surface to stay, so the guide's style was made dark.

## Colours
| Use | Value |
|---|---|
| Background / sidebar | `#141210` / `#0e0d0b` (warm black, not blue) |
| Card / raised / pointed at | `#1d1b18` / `#2a2723` / `#36322d` |
| Lines: fine / strong | `#322e29` / `#464039` |
| Text: main / second / quiet | `#f4efe6` / `#cdc6ba` / `#989084` |
| Accent | `#ff6b1a` with dark writing `#17130f` |
| Win / loss / good / gold / extra | `#6fa8dc` / `#e3544f` / `#86bd72` / `#e2b958` / `#86b8ad` |

## Type
Barlow Regular and SemiBold for text and values, Barlow Condensed SemiBold for headings and large numbers. Sentence case everywhere, no spaced capitals. All text is scaled by 1.14.

## Shape and spacing
Corners 6 px (cards) and 4 px (everything else); spacing in steps of 4 px; card padding 16 px. Cards are solid with one fine line: no glass, blur, glow, gradient or shadow on cards.

## Rules
1. Orange marks only the one most important action of a view, the active page and "Spiel gefunden!".
2. Switches that are on are cream, not orange.
3. Colours carry meaning: win, loss, rank, tier, augment rarity. Nothing is coloured as decoration.
4. One show piece: the status panel turns fully orange when a game is found.
5. If Windows' "animation effects" are off, nothing moves.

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
| Left out on purpose | 3D, shaders, background effects, scroll effects |
