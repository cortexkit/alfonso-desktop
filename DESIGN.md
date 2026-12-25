# Designing in Alfonso Desktop

Read this before you draw or build any screen in this app, whether you are a person or an agent.
It points to the real parts; it doesn't copy them. When this file and the code disagree, the code
is right and this file is out of date: fix this file.

## The four rules

1. **Build only from the shared parts below.** If the part you need doesn't exist, first add it to
   the shared parts, with a scene and a test, and say so in the pull request. Then use it.
2. **Only named values.** Colours come from the palette, and sizes, spacing, radii and control
   heights from the scale. A literal number or colour in a pane fails the fences (see Checks).
3. **Picture the whole window**, never a pane cropped alone.
4. **An approved screen changes only with a maintainer's agreement**, given on a picture of the
   change.

## Named values

- **Colours:** `src/palette.rs` (`Palette`: `ink`, `ink_2`…`ink_4`, `sheet`, `sheet_2`, `rule`,
  the washes and rules for info, ask, picked and neutral, `danger`, `warn`, `ok`), and
  `src/palette/kinds.rs` for the swatches of kinds (files, rooms, plots, code). Fence:
  `src/palette/fence.rs`.
- **Type, spacing, radii, control heights:** `src/ui/scale.rs`.

| Type style | Size / weight / line | For |
|---|---|---|
| `CAPTION` | 10.5 semibold, in capitals | Pane and section labels ("BOARD", "FOLDERS") |
| `META` | 11.5 regular | Times, counts, secondary lines under a title |
| `TEXT` | 12 regular | Rows, notes, most of the app |
| `LABEL` | 12 medium | Buttons, chips, field labels, tabs |
| `BODY` | 13 regular | Prose: chat, dialogs, documents |
| `TITLE` | 13 semibold | A row's or card's title |
| `HEADING` | 15 semibold | A dialog's or a section's title |
| `PAGE` | 20 semibold | A place's page title |
| `FIGURE` | 30 semibold | One big number (Analytics, Usage) |
| `CODE`, `CODE_SMALL` | 12 / 11 mono | Commands, paths, code |

Line height is the style's own; a style is never resized at a call site.

**One pointer rule.** The pointer's shape says what a press will do, the same everywhere:

- **The hand** over every enabled thing a press acts on: buttons, icon buttons, links, chips, tabs,
  switches, segmented choices, choice cards, tiles, rows and cards that open or pick something,
  disclosure arrows and headings that fold. An option in a list you pick from (a picker's list, the
  names list, ⌘K) is such a row.
- **The text cursor** over text fields and over text that can be selected.
- **The arrow** over a disabled control, over the items of a menu (a context menu or one that drops
  from a button), as the system's own menus do, and over everything a press doesn't act on,
  including the invisible layer that only closes a popup when pressed.
- **Resize cursors** over dividers and other drag handles.

The window asks Rune for the hand over every element with a press handler (`Cx::press_cursor` in
`view`, `src/main.rs`), and Rune keeps the arrow on a disabled one, so a control needs no
`.cursor(..)` to get the hand. Name a cursor only for another shape: `Cursor::Default` on a menu's
row or a press-catcher, a resize cursor on a handle. A control that still names the hand itself
must drop it while disabled (`ui::hand_if`), because a named cursor wins over Rune's. Check:
`src/screen_tests/pointer_cursor.rs` points at everything pressable in every scene. Without one
rule, neighbours in one row disagree: the paperclip and Send of a message box once showed the arrow
beside a model picker and microphone that showed the hand.

**Nothing touches.** Words never sit flush against the next thing. That covers a heading, a label,
a note line, a row's fill (picked, hovered), a card's edge and a control. Keep at least 8 points
between them (`S8`), and 12 points (`S12`) above a group heading that follows other rows. A list's
group heading leaves 8 points before its first row, because that row's picked fill would otherwise
run up to the heading's words. Check the picture with a row picked, not only at rest: at rest
nobody sees a fill that touches the heading over it. The scale names this room: `CLEAR` (8) between words and the next unlike thing,
`GROUP_ABOVE` (12) over a group heading and `GROUP_BELOW` (8) under it. Use those names, not the
steps they stand for, so every list keeps the same room.

| Spacing | 2 · 4 · 6 · 8 · 10 · 12 · 16 · 24 | Gaps and padding take one of these |
|---|---|---|
| Pane gutter | 14 (`panes::GUTTER`) | The inside edge of every pane |
| Radii | 4 chips · 6 controls · 8 cards and rows · 12 pane panels · 14 dialogs · pill (half the height) | |
| Control heights | 20 chip · 24 small · 28 regular · 32 large | Buttons, fields, segmented choices |

## Shared parts

- **Window frame:** title bar, rail, status bar (`src/shell.rs`, `src/rail.rs`); a page's splits and
  panes (`src/holder.rs`). Pane head: `panes::HEAD`.
- **Rail header and panels:** `src/rail/head.rs` draws the open rail's header (the title
  "Fonsos", Filter and sort, New, and the applied filter's tag under them) and the collapsed
  rail's one list button; `src/rail/panel.rs` opens one panel at a time beside the rail: Filter
  and sort (`src/rail/panel/filter.rs`), the New menu, and the collapsed rail's menu. Their boxes
  take the `RAIL_*` and `CONTROL_*` sizes in `src/ui/scale.rs`. The rail's rows and headings keep
  the app's own type and the `GROUP_ABOVE` and `GROUP_BELOW` room, in every order.
- **Dialog frame:** `src/dialog.rs`, with `Frame`, `Head` (title, subtitle, tile, close; `Head::field`
  for a list you type into), `Foot` (key hints, note, actions, Cancel, and a `leading` control
  such as a step's Back), `form_button`,
  `foot_action`, `head_tile`, `key_cap`, `hint_line`. Every dialog uses it, and so does a step
  inside the ⌘K list.
- **Controls:** `src/ui/kit.rs`: `button`, `icon_button`, `switch`, `disclosure`,
  `tag`, `choice`. `src/ui.rs`: `label`, `icon`, `pressable`, `field`, `key_chip`, `badge`,
  `filter_chip`, `switch_segment`, `floating`, `avatar`, the focus ring and the markdown styles.
- **Choices and pickers:** `src/ui/picker.rs` (a searchable menu), `src/ui/choice_card.rs` (a
  card with a round mark, tick box or lock).
- **Secrets:** `src/ui/secret_words.rs` (masked word fields, wiped when taken).
- **Empty panes:** the grey disc, title and line in `src/panes/mod.rs` (`EMPTY_*`).
- **Holds:** the hold disc in `src/chat/pane.rs` (`hold_disc`) and the window's hold in
  `src/state/reset_hold.rs`. Every stop or permanent change uses it.
- **Icons:** Lucide, generated into `src/icons.rs` by `script/icons.py`. Add icons there, never
  inline.

## Reference screens

The approved look of the main screens is what the scenes in `src/main.rs` draw;
`script/try.sh` draws them.

The rail's header and its panels were approved as pictures of seven states: at rest, with two
projects chosen, sorted by name, sorted by project, with New open, collapsed with its menu open,
and with Filter and sort open. The scenes `rail-lists-rest`, `rail-lists-chosen`,
`rail-lists-name`, `rail-lists-project`, `rail-lists-new`, `rail-lists-collapsed` and
`rail-lists-filter` (`src/rail_scenes.rs`) draw those states from the sample at 980 × 640,
1280 × 800 and 1728 × 1080, with the rows the pictures list; the rail orders them and counts their
badges itself. The header's and panels' boxes are compared with the approved ones; the rows and
headings are the app's own and are only reported.

## Checks

- `src/palette/fence.rs` fails on a colour outside the palette.
- `src/screen_tests/rail_panels/` drives the rail's header and panels by pointer and by keyboard.
  Its `rings.rs` checks the drawn pixels: a click draws no focus ring, not even round a field's
  box, and the keyboard draws one. A box round a field rings with `focus_visible_within_ring`;
  `focus_within_ring` rings a click as well.
- `src/screen_tests/nothing_touches.rs` draws scenes whose lists have group headings, at both
  reference sizes, and fails when a heading's words come closer than `GROUP_BELOW` to the first row
  under it or `GROUP_ABOVE` to a row above it. Add a scene there when a new list gets group
  headings. Its ignored `survey_every_scene` lists every place in every scene where words come
  closer than `CLEAR` to the next box: run it by hand with `NOTHING_TOUCHES_OUT` naming a file.
- The scale fence beside `src/ui/scale.rs` fails on a new literal size, spacing, radius or control
  height in a pane. Sites from before the fence are listed in it, by file; that list only shrinks.
- `crates/design-check` compares a scene with a picture you give it (box positions
  within 1 pt, colours, whole-picture difference).

## Words

Plain words for a reader who doesn't know the system: no module ids, no internal names, curly
apostrophes. A module goes by its plain name ("Agent Coordination", "Voice and Media"). Screen text
never names a step the person is spared.
