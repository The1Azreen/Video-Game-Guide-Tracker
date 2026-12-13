# JAGT — notes for working on this repo

Rust + egui 0.31 desktop app. UI in `src/app.rs`, data model in `src/model.rs`, checklist parsing in
`src/checklist.rs`, link handling in `src/links.rs`, fetching in `src/online.rs`, look in `src/theme.rs`
(shared with the JAMP music player).

## Layout rules (these have caused "windows moving on their own" bugs before)

- A resizable `SidePanel` remembers its width as the width of whatever was drawn in it. Content that is
  even 1px too wide makes the panel creep wider every frame and snap back when the user drags it.
  - Side panel contents always go through `contained(ui, ...)`.
  - A text box with a button next to it: use `input_row(...)`, never `desired_width(available_width() - N)`.
  - Never put a bare `with_layout(...)` in a top-down `Ui`: it takes all the height left and centres its
    contents in it (rows end up mid-panel). Give it a size with `allocate_ui_with_layout`, or use `horizontal`.
  - Rows of buttons in a side panel: `horizontal_wrapped`, so they wrap when the panel is narrow.
- Lists must not reorder themselves while being used (the games list is sorted by status, then title).
- Ticked checklist items keep their height; "Hide done" removes them instead.
- egui memory (scroll positions) is not persisted: `persist_egui_memory` returns false.

## Performance

- Checklist rows off screen are skipped using `row_heights` (keyed by guide + item, with a fingerprint of
  everything that affects height: see `row_fingerprint`). Anything new that changes a row's height must go
  into the fingerprint.
- Idle redraws: ~15 fps only while the stars animate (focused window, animation on); otherwise 1 s.
- The unsaved-changes check serialises the whole library; it only runs on frames with real input.
  So big things stay out of `library.json`: guide text for the reader lives in `jagt-data/pages/<guide>.txt`.
- The reader (`reader_view`) lays out only the lines on screen, using estimated heights corrected as
  lines are drawn. `find_line` matches items to lines (normalised quotes/spaces, area heading first);
  check it on real pages with `JAGT_PAGE="a.txt;b.txt" cargo test reader_finds_items -- --ignored --nocapture`.
- The Backlog Games tab (`games_tab`) caches its rows (`backlog_rows`) keyed by the filters, so a list
  sorted by length doesn't reorder while you edit a length; Refresh bumps `backlog_epoch`. Table and covers
  draw only the lines on screen. `cargo test --release bench_backlog -- --ignored --nocapture` times 1000 games.
- The header puts its buttons beside the icons only when last frame's width (`header_right_w`) fits, else
  on a row of their own; `header_buttons_never_cover_the_icons` checks 900-2560 px.
- Box art lookups go on `Online::send_low`, behind everything else; the explorer and covers grid ask
  only for tiles on screen.
- Ticks are dated in `autosave` by diffing with the last snapshot (`Library::stamp_ticks`), so every way
  of ticking gets a `done_at` without each path doing it.
- Benchmark on a copy of a real library:
  `JAGT_BENCH_LIB=path/to/copy.json cargo test --release bench_frames -- --ignored --nocapture`

Hotkeys (`hotkeys.rs`, `global-hotkey`, Windows only) are registered in `App::new`, never in tests.
The mini window is an immediate viewport; in tests (no backend) it draws as an embedded window.
Play sessions stop in `on_exit`; one left by a crash is dropped on startup if over 12 h old.

`cargo test` includes `app::tests::side_panels_stay_where_you_put_them`, which drives the real UI headless:
it drags both panel edges, resizes the window, and fails if a panel moves on its own or if anything in a
side panel is wider than the panel. `input_row_stays_on_its_line` checks rows keep their place. Run
`cargo test` after any UI change.

The exe has no console in any build (`windows_subsystem = "windows"`); `--help`, `--parse-checklist` and
`--html-to-text` attach to the terminal's console to print. The user runs `target\release\jagt.exe`, so
rebuild with `cargo build --release` after changes.

## Importing and accounts

- `checklist::parse` recognises: emoji-marked guides (KH), quest blocks with From/End lines (Fire Emblem),
  numbered items (`Quest #12`, `Gold Beetle #3:`), counted collectibles (`Miman - 5`), `Name - how` reward
  lines, `|`-separated trophy lists (PowerPyx), and plain lists. When changing it, re-run it on real pages
  (`--html-to-text` then `--parse-checklist`) and compare counts; it's easy to fix one site and break another.
- `accounts.rs`: Steam Web API and OpenXBL. Response parsing is unit-tested on sample JSON; the live calls
  need the user's keys. Keys live only in `jagt-data/settings.ron` (gitignored).
- `table.rs` reads spreadsheets (CSV from `links::sheet_csv_url`, or tab-separated pasted cells) and guesses
  the item / area / done / number columns. `Guide::import_mode` records how a checklist was read ("text",
  "headings", `TableMap::encode()`), so update checks read the new page the same way (`read_items`).
- `contents.rs` turns a contents page's links into items with their own `url` (import mode "links");
  `merge_contents` keeps chapter-detail areas ("... › <chapter>") when the contents page is re-read.
  Check a real page with `jagt --parse-contents saved.html`.
- The inbox (`jagt-data/inbox`, `check_inbox` every 2 s) matches saved pages to guides or chapter items by
  `contents::page_url` + `same_page_key`, and offers them in Guide updates; files move to `done/` or
  `unmatched/`. Test apps get their own pages and inbox folders (tests run in parallel).
- `Guide::hidden_areas` are out of play: not drawn, not counted in progress, skipped by `next_index`.
  Folded areas are UI state, kept in settings (`Saved::closed_areas`), not the library.
- Re-imports and updates go through `model::merge_steps`, which carries ticks, tick dates, notes and images
  over by item name (same area first). Update checks compare `model::page_body` (comments cut off).
- `checklist::is_page_noise` drops bylines, comment dates and ad slots ("Advertisement. Disable by...").
- Backlog import: `accounts::steam_owned` (GetOwnedGames) and `xbox_owned` (OpenXBL titles). Games already in
  the library are matched by app/title id or name (`same_game`) and never added twice.
- `Library::tidy_backlog` runs every frame: it dates newly Completed games (`finished`, for the stats) and
  drops finished / dropped / deleted games from `up_next`.
- Box art comes from Wikipedia's pageimages API with `pilicense=any`, and is only accepted from a page whose
  title matches the game.

## Data

The user's library is in `jagt-data/` (gitignored) when run from this repo. Back it up before editing it by
script, and only write it while the app is closed (`tasklist | grep -i jagt`). Daily backups are in
`jagt-data/backups/`. The user commits to `main` and wants work pushed there. Never launch the app on the
user's screen to test; use the headless test, or a copy of the exe in a scratch folder with its own `jagt-data/`.
