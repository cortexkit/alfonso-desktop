# Pages with rules of their own

What isn't obvious about single pages and windows.

## While a button waits

A press that starts a check, read or save leaves the button in the same place and at the same width: it dims in place, keeps keyboard focus, and takes no further presses (`aria_disabled`, not `disabled`). Nothing above or beside it appears, disappears or changes height; put any waiting message below the control or give it room that stays there. Apply everything the answer changes together, in one update, without delaying a changed result. Don’t show waiting words such as “Checking…” until half a second has passed; keep them for at least 400 ms if the same button stays, and keep the button dimmed for at least 400 ms when the answer changes nothing.

## Keeping the page while it reads

When a date, filter, search, or refresh asks for another view of the same thing, the controls show the choice straight away. Keep the last complete view in place, including its scroll position, and replace it once the newest choice has answered. After a short wait, dim the retained content without letting it take presses; any longer wait is said beside the controls, not in place of the content.

Show another thing’s own retained content or its named frame, never the previous thing’s data. Put “Reading…” in the content only if nothing has been drawn there yet. If a refresh fails, keep the old view and explain why; if a different view fails, replace the old view with the reason.

## A Fonso's details

**Change…** in About's first row opens one editor for the name and avatar. It starts with the name selected. Tab goes to the avatar types, Randomize, Cancel and Save; the arrow keys choose a type, and R randomizes only from the types. Return saves from the name or the types. The editor shows only what can be changed: in particular, an avatar needs a versioned picture from the identity hub. Save is available only for a change.

A Fonso's details are one window with a list of pages at the left (`src/dialog/details/window/`). Everything in the app that opens a Fonso's details opens this window at About, or at the page for retiring where the person pressed Retire. The rows of About, its folders and its own GitHub bot are saved at once, each by its own press. Abilities, Skills, Automations and Tools share one draft and one Save, which `src/dialog/persona_config.rs` holds inside the window; the bar at the foot shows it on every page while something isn't saved. Closing the window or leaving it for another place asks first, counting both the shared draft and any unsaved change to the name, avatar, purpose or answer slider on About. Since the shared Save cannot save the About rows, the question offers only Keep editing and Discard when an About change would be lost. Escape on About still cancels the slider there; it does not cancel the slider from another page. A larger change, such as another persona, a move or a retirement, is a page inside a page, with a way back; a change that has started goes on after the person leaves that page. For a Fonso on another computer the same window reads and writes through that computer, and where a change can only be made at that computer, a line saying so stands in the button's place. Before a hire there is no Fonso to show: the tools, flows and skills its persona would give it are a page of their own over the hire form.

The command list finds Retire and Archive for the Fonso whose details it offers. These commands open the same reviews as the details buttons, only while the buttons would be available. Choosing a command sends neither change.

## Permissions while a computer starts

Once the lists have been read, Allowed now and History name the computers whose entries are missing because this app is not paired with them. Open Computers goes to the same list that offers pairing. A computer the app is already paired with still gets the usual notice if its entries cannot be read.

If Approvals says the computer's module list is incomplete, Permissions and the Permissions page in a Fonso's details show that computer's starting notice instead of an empty-list or no-matches message, and omit the count. Rows from modules missing from the computer's list stay as last read, without removal buttons. A missing row does not settle a removal until a complete list answers. Only a visible Permissions page asks for the extra reads: after 5, 10, 20, and 40 seconds, then once a minute until the list is complete.

## A new project on another computer

In **New Fonso**, choose **On another computer…** at the workspace or project step. The project form keeps the name you typed. If only one paired computer can add the project, Alfonso selects it. Otherwise, choose the computer first. If that computer has no matching workspace, you can add one without losing the project name or folder.

Once the project is registered and its folder is approved, **Hire a Fonso…** opens the hiring form for that project on that computer. It does not hire anyone.

## The start page

A person without an active Fonso sees one page in place of the title bar's pages: connect an AI plan, then make a Fonso (`src/panes/start.rs`, its rules in `crates/core/src/panes/start.rs`). It must never greet somebody who has Fonsos, so `page` in core asks for proof: the list of Fonsos was read whole and its last read didn't fail, this computer is connected, and every paired computer answers. While the account is still opening, or can't be opened, the page stays away too, since other computers may exist. A Fonso counts as archived only when Entorhinal says so now. The views, which say themselves what they wait for, stand in every other case. A Fonso just hired takes the page away before the list names it (`Held::hired` in `src/source/start.rs`).

The page sends nothing. Its buttons open the Add dialog of Sign-ins & keys at one provider, and New Fonso at its last step with a workspace, project, persona, harness, model, name and creature filled in (`begin_at_hire` in `src/panes/commands/new_alfonso.rs`); each of those dialogs sends only on its own press. The persona goes into the hire by its Catalog package, which Prefrontal installs as part of the hire where it is missing. Archived Fonsos are Fleet's last cards, so the page's link to them shows Fleet in that window until it shows another page.

## Several windows

The person can open as many windows as they like, and every window in the window file (`src/placement.rs`) opens again at start as it was left.

- **Shared `App`:** the daemon's data, the pages, chat levels, unsent drafts and settings.
- **Per-window `WindowState`** (`src/state/window.rs`): the page it shows, its picks, rail and dialogs, each pane's cursor and scroll, its draft editors, its input gate and its hold. A draw reads `InWindow` (`src/state/in_window.rs`): the app and the one window it draws.
- **Reads:** the poll reads what every open window shows together (`src/state/in_sight.rs`).
- **Writes:** each window's gate settles on its own, and a press in one window never lets through what another shows. A hold finishes only in the window it started in.
- **One holder:** a dialog that acts on one thing is open in one window at most (`crates/core/src/one_holder.rs`, `src/dialog/one_holder.rs`). Opening it from another window brings the holding window forward; where the system won't, the dialog moves into the window the person is in. The recovery key's dialogs (Manage, the review that creates or replaces the key, the file choice, the passkey file and taking the other computers' key) share one hold and are only ever brought forward, never moved: one may be waiting on the vault, whose answer goes back to its own window. Add MCP Server… moves, and arrives as a new opening that has approved nothing and holds no key: what its earlier press comes to reaches no window.
- **A question over a form:** a question opened from its notification stands over a dialog that holds something the person typed or picked, and takes the place of any other (`QuestionOpens` in `src/dialog/forms.rs`). A dialog that shows the recovery key, or in which the computer is asking the person to verify it's them, stays in front, and the click only brings the window forward. The gate takes the question as a new page. An answer for a covered dialog lands in it there, or once it is in front again, and never moves the keyboard meanwhile.
- **Drafts:** a shared draft carries a revision (`crates/core/src/drafts.rs`); a send goes only from a window that drew its current revision.
- **Settings' page:** a window saved on Settings keeps which page it showed, by the page's own name in the file (`crates/settings/src/panes/settings/saved_page.rs`). A page that exists only once a service has answered shows that it is loading until then, and gives way to Appearance & input if it isn't there. A press meanwhile wins.
- **About:** the last Settings page lists the running app's version, links to support, privacy and terms, and the app's open-source licenses; it keeps the saved page name `licenses`. The account sign-in choices on Computers also link to privacy and terms; a scripted window or one drawn only for a picture never opens these links.

## The rail's list

When a Fonso's last turn ended in an error and it isn't working again, the rail and Fleet mark it as stopped by an error. Seeing its chat in an active window after the error is known clears the mark on this desktop; a later error can mark it again. The mark takes its information from the computer that holds the chat and does not change the Fonso's order or ask count.

The rail's Sessions list also marks quick sessions that stopped by an error, including on paired computers. The mark replaces the line below the title; its help still gives the details normally shown there.

Each window's rail lists the Fonsos by one typed choice, its `RailList` (`crates/core/src/panes/rail.rs`): an order and the workspaces and projects chosen. Core lays it out once for the window (`rows::lay_out`): headings, rows, and the stops the keys reach. The open rail, the collapsed rail, the window frame drawn by Rune’s UI library, next and previous, the number keys and the command list's shortcut chips all take that one order.

- **Order.** Workspaces by name, then id, with No workspace last; its heading is left out when it would be the only one. Within a workspace, Most asks (the default) ranks heads by their own badge (`Model::need_counts`: waiting asks and approvals, less those parked), highest first, then by name and id. Each head’s reports follow it, sorted the same way among themselves. Name is flat, by name and id. Project orders by project name and id, No project last, then nests reports in name order within each project. Both nested orders indent two levels. A deeper report starts at the left edge again, right after its supervisor, and names it. No status, activity, time, fleet order or hash decides a place.
- **Filters.** A choice is an id, never a label or a place in a list: a whole workspace (its heads and every project in it, now or later), a project wherever it is, a workspace's No project, No workspace, or No workspace's No project. No choice means every workspace. A choice matches only by the workspace and project on each fleet row; an id no row carries matches no one, never everyone. Choices are kept as the person made them: a refresh never adds to them or folds them together, and Fonsos under two overlapping choices are listed once. The rail, Fleet's cards and the Artifacts place follow the window's choice; global counts, alerts, the Needs list and a Fonso's own panes don't. Filter and sort (`src/rail/panel/filter.rs`) works on a draft that Apply puts in place once and Cancel, Escape or a press outside drop. Its tree comes from the fleet and the Projects registry's last list; the panel asks for that list only while it is open.
- **Applied filter.** A dot marks the Fonso rail's filter button without changing the header height. It turns amber when a hidden Fonso waits for the person, and the button's label and help name what is shown and how many hidden Fonsos wait. The open rail counts active Fonsos hidden by the filter after its last row, not including those still listed under Also in this view. Show all clears the choices without changing the sort, as does the Show every workspace command.
- **Records.** A window's record in the window file and the views file each keep one optional key, `rail_list`: `{"sort": "asks" | "name" | "project", "choices": [...]}`, each choice written `{"workspace": id}`, `{"project": id}`, `{"no_project": id}`, `{"no_project": null}` (No workspace's No project) or `{"no_workspace": true}`; an empty array is every workspace (`saved_rail` in `crates/core/src/views/saved.rs`). The sort and choices are read together: a `rail_list` this build can't read is read as absent, and the rest of the file still loads. An earlier build's `scope` is read only where `rail_list` is absent: null or an empty id means every workspace, and any other id means that one workspace in Most asks at once, before the fleet answers, kept until the person clears it. `scope` is never written. A record with neither key takes the views file's list, the first window takes it when there are no records, and a new window starts with the list of the window it was opened from. A look-only window saves nothing.

## What every list and form does the same way

- **Ticks:** a list that takes several answers draws `ui::tick::tick_box` on each row, one that takes a single answer `ui::tick::round_mark`. No page draws its own.
- **What isn't known:** a field or line that stands by itself is left out when nobody knows its value. Only a table's column keeps the dash.
- **Logos:** a service's logo comes from `service_marks::mark`, by the id the vault gives the service, so it has one picture everywhere.

## Letters as keys

A pane's single letters are commands only while a key gave it the keyboard. After a click in a pane with a message box, a typed character goes into the box instead (`src/chat/after_click.rs`). Escape, Tab and the arrows make the letters commands again. A test that presses a pane's letter focuses the pane as a key does: `tx.focus(pane_key(pane), true)`. Layout mode ends when a text field gets the keyboard.

## Page tabs

The strip of page tabs scrolls; `keep_front_tab_in_sight` in `src/shell.rs` brings the tab in front into sight when another page comes to the front, a page moves, or the strip or its tabs change width. The button for hidden pages only shows a page, as a press on its tab does, and authorises nothing.

## Reports in Analytics

Overview and Explore keep the last 12 answers, up to 32 MiB of estimated row storage, without dropping answers the view needs now. A report belongs to its exact range, groups, filters and computer scope. On return it stands while a refresh is due or in progress. At most two reads for reports no longer shown can still fill the cache. A connection change or Spending Tracker restart retires outstanding reads and makes the held figures due again; the view keeps those figures and their coverage meanwhile if their calendar still matches.

## Runs in Analytics

Spending Tracker groups calls by execution: one job with its member runs, or one standalone run. The desktop keeps that order and identifies an execution by its full key, including the computer. The list shows figures for the selected dates. The detail also shows the whole execution. Unallocated plan fees have their own line; the app never adds them to the reported total.

Windows share one Runs watch. Each window reads its own pages and refreshes the rows in sight. A reply for an old filter or date range cannot update the list or totals. Opening a transcript follows the recorded run and message, not the latest message in the chat.

## What an update of this computer says

The update dialog says what `ck` says, each fact once (`crates/core/src/panes/update.rs`):

- A plan with `in_place` restarts CortexKit without ending chats, so the review promises that chats go on. Without it, it says that Fonsos pause for about a minute.
- `ck`'s notices stand above the parts while an update runs, and below them at the end.
- A module that didn't run before the update and still doesn't is no failure. Its row says so; the end page repeats it only when the row doesn't.
- When an update turned settings protection on, the end page says it with the sentence that setup uses.
- `macos_too_old`, from a plan, a run or setup, offers Close alone: trying again can't help before macOS itself is updated.

## Markdown and its tables

Markdown that can hold a table is drawn through `src/ui/tables.rs`, never with `Markdown::build` alone. It measures the words' width, lets the columns narrow, and has what doesn't fit scroll inside the table's frame. Its bar and its keys only move the table and authorise nothing. Where a view asks Rune which part of the source is selected, it hands its key to `with_tables_in_root`: Rune looks for that key on the Markdown's own element.
