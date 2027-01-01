# Chats and stored pictures

How a chat is read, kept and drawn, and where the pictures of chats and questions come from.

## Chats

Every chat operation (lists, reads, sends, uploads, Stop) goes through Occipital. Agent Coordination names the session for each Fonso in the fleet. Agents and Projects records which runner holds it. Only chats on some runners can be read (`Readable` in `transcript.rs` in `alfonso-chat-facts`). Chat Views serves a chat as one finished list of entries: a watch (`session.chat_watch`) tells what changes at its end, and a read (`session.chat_read`) brings any other part. `list/` in `alfonso-chat` decides what to ask, when to ask again, what a refusal means and what an answer changes in the chat. It has no connection and never waits, so that other Alfonso apps can use the same rules: `Follow` (`list::follow`, from the crate that Chat Views shares) takes what happened to one chat as an event with its time, and says what to do; `Chats` (`list/chats.rs`) says which chats are held and which have a watch; `Screens` (`list/screens.rs`) takes in everything that came for all chats in one pass, and says which screens changed and which draw from another part of their chat now.

`src/source/chat_list.rs` sends the requests and manages the watches and clock. Only the live app keeps copies on disk so a Fonso’s chat or a quick session can appear immediately at startup. Leaving the account removes copies from paired computers (`src/source/chat_list/kept.rs`).

Each window reports which chats it shows on every poll (`src/state/chat_screens.rs`). Other information, such as whether a question from a Fonso still needs an answer, comes from `src/state/chat_beside.rs`. Chats for Fonsos, quick sessions, workers and runs use the same path on this computer and on paired computers. The available actions differ (`src/chat/subject.rs`). Chat Views limits the number of watches per connection. `watches.rs` in `alfonso-chat-facts` allocates them to chats. After ten seconds without a watch, a visible chat tells the person it isn’t receiving updates.

After the first minute, a chat on a visible pane can read ahead in Conversation while the pane shows more detail. The focused pane goes first, then the most recently shown. The app adds one hidden screen next to the real one and lets the same follower fill the short end of the Conversation view, at a lower priority than visible reads. The hidden screen leaves before the real one so it doesn't change chat or watch retention. A successful answer is saved with the chat; if it is later let go, the app waits an hour before reading it ahead again. A failed speculative read waits for another visit and at least ten minutes. This applies to Model Runner and to other programs only when their running Third-Party Harnesses module advertises `session-read-direct/v1`. It doesn't wake an idle paired link, use a relay, or run for a picture or a look-only window.

A short stretch at the end of an incomplete chat rests at the bottom, so earlier messages fill the space above it. “Reading earlier messages…” appears in that space after 300 ms, without adding a row. If the read reaches the beginning while the pane is still short, the rows stay where they were until the person leaves, scrolls or writes. A chat already known to start there still opens at the top. While a new level has no rows, the pane keeps drawing the old level dimmed, with its row controls off.

Slow reads and watch openings record timings, entry counts and versions under `chat list:`. A read ahead of its watch's version waits; a matching notice can arrive either before or after it. A new watch invalidates outstanding reads from the old opening. Pane timings record when the new rows are first drawn and when the pane is full or the chat has no more rows to load. None of those lines record message text or row names.

A Fonso's pane can stay open after the fleet stops listing it. Once the pane no longer draws the Fonso, it no longer asks for its chat. Recent chats normally keep following out of sight, but not when both of the fleet's complete lists no longer name their Fonso. A chat service that doesn't know a session yet is not proof that the Fonso is gone. A Fonso that returns, or a transcript the person opens, can be followed again.

`alfonso-chat-rows` builds rows at one of four levels of detail. It describes the icon and spacing for each row, and `src/chat/` draws them. When only the text of a reply grows, `list/grown.rs` examines just those passages and identifies the rows that changed. Other updates examine all the entries held for the chat, at most 3,000.

Panes showing the same part of a chat share its entries but build their own rows. Rune, the UI framework, reuses a row until its inputs change. Each value a row reads from its pane must be part of its cache key or have a cell of its own (`reader_viewport` in `src/chat/pane.rs`). When several tool calls share a background, each row draws only the part behind its own call. Tests compare each incremental update with a fresh layout of the whole chat.

What is written appears a few words at a time (`list/pace.rs`). After five minutes off screen, the app discards the rendered rows but keeps the entries for as long as it holds the chat. A message goes out with an id the chat's host uses to take it at most once.

The files added to a message that isn't sent are kept with its words: under the message's own entry in `drafts.json` as `files`, each by name, type and SHA-256, with the bytes once in `drafts-files/`. So a file that changes on the disk later is still sent as it was added. A version from before this reads the words and quotes and passes the files over; the next save it makes drops them.

Undo in a message box also brings back a removed file or quote, and Redo takes it out again. The box remembers the words at each removal so newer typing can be undone first. A shared draft shares its removals across windows, but each window still has its own typing undo. Each box remembers at most ten removals and 64 MiB of file bytes, only until the box is sent or cleared or the app quits. The removal history is never saved with the draft.

Quick sessions keep a separate draft for each computer, runner, program, session and window. Opening the session restores the words, quotes and ready files, not a Send request. If the app closed during the first Send, that draft stays blocked until edited. A missing file must be removed before sending. Messages already in the quick session’s outbox share the same drafts file as Fonsos’ outgoing messages, with their own ids, states and files. They appear in the session again after a restart, but don’t send themselves. When the session is known to be gone, its outgoing records are removed from disk, even if a window still shows its last copy.

The sidebar switches between Fonsos and Sessions in every window. The New menu offers a quick session only when at least one computer advertises all the required Agent Coordination operations. Each computer's own module catalog decides its readiness; the operations are listed in `src/source/quick_sessions/readiness.rs`. If the connection to this computer explicitly refuses the list or watch as an unknown operation, the rail says where to update CortexKit when it has no rows to show.

A question that a Fonso asked can be with the Fonso it reports to instead of the person. Every `ask.get` asks who has it (`with_recipient`), and the answer's `recipient` is `Ask::recipient`; a Prefrontal that doesn't know `with_recipient` yet answers `null` for such a question, as for one it no longer keeps, and the app guesses nothing from that. Such a question is drawn "Asked Ada" and "Waits for Ada", opens to be read only, and is in no list, badge or notification of what waits for the person. Its read holds until something says that it is over (`crates/wire/src/wire/ask_calls.rs`): the end of the call that filed it, or its arrival in the person's own list, when that Fonso passed it on; an open dialog then becomes the ordinary one in place (`src/panes/ask_dialog/passed_on.rs`). Its files are read by their own ids, as Prefrontal refuses the person a read that names such a question.

## Opening a file from a tool call

On a call's View, a file's head opens the whole file at its first shown line.
A press on a line opens it at that line; dragging over the words still selects
them. Tab reaches each file's head once, Up and Down pick a line, and Return
opens it. Escape returns to the call at its previous scroll position.

The call's detail identifies its project root and computer, with its record as
a fallback. Older calls use the chat's known computer and, for relative paths,
its known project folder. Another computer or an unknown one leaves the words
plain. The app resolves relative paths within their root and uses the document
reader's existing local file read, not a command, URL or share. If the whole
line's text moved, the reader looks up to 200 lines either way. When it cannot
find the text, it goes to the original line and says the file changed. A search
snippet or a cut grep line opens at its number without comparing the text.

## Stored pictures

The pictures of asks, and those a Fonso sends in a chat, are stored files of Prefrontal, named by artifact id, and a stored file never changes under its id. `src/stored_pictures.rs` is the app's one store of them, for every window and every opening of a dialog: the small copy that is drawn, and the picture's own size. It fetches a picture from the cache folder (`Alfonso/pictures` in the system's one, `crates/wire/src/wire/picture_cache.rs`) and otherwise from the computer that keeps it, with every file, decode and small copy off the window's thread. In memory it shares one bound with the copies of pictures the person sent (`src/chat/files.rs`) and never lets go of one on screen.

The files of asks that wait on the person are read before anybody opens them (`crates/core/src/panes/ask_dialog/read_ahead.rs`): the newest ask first, two at a time, within a bound on files and bytes, only while nothing the person looks at is being read, and not over a paired computer's connection that is idle or goes through the relay. Files attached to the ask go whole into the reader's own cache, so the reader opens them at once. A run that may only look, and one of the sample, reads nothing ahead and doesn't touch the folder.

A picture's frame is decided when it is first drawn: by the size the message, the service or the store gives, or as the largest frame. It keeps that size for as long as the dialog is open or the pane shows that chat, whether the picture comes late or not at all, so nothing around it moves.

## Running times and places

The time beside "Working", those of running calls and "Running for" beside a transcript count to the present moment, never to the last arrival. Each is a text of its own that `src/state/running_calls.rs` writes again once a second while it is in sight, so no row is built for it, and a window that is hidden or covered isn't woken.

A provider's published account reset can stand under the message that hit the limit. Shared chat rules choose and word the date from the reply. A local outbox caption is refreshed at the next change of wording, up to the reset itself; afterwards it keeps the past time without a countdown. A corrected refusal can lose its reset date without being refused afresh. None of these display changes counts as a receipt or changes when the message may be sent again.

Each chat has a scroll area of its own, named by its pane and its chat (`viewport` in `src/chat/subject.rs`). A pane keeps where each of its chats was left as the entry at the top and how far it was scrolled into, while the app runs. A chat left at its end comes back at its end, and a place that is gone from the chat leads there, too.
