# Security policy

## Reporting a vulnerability

Report vulnerabilities privately through GitHub: open the repository's **Security** tab and choose
**Report a vulnerability** (<https://github.com/cortexkit/alfonso-desktop/security/advisories/new>).
Do not open a public issue, pull request or discussion for a suspected vulnerability.

Say what you found, which version it affects and on which system, and how to reproduce it. A
reproduction with `cargo run -- --sample` or with a test is enough. Please do not test against
someone else's computer, devices or accounts.

## What the app is trusted to do

Alfonso Desktop is a client of the CortexKit daemon on the same computer. A Fonso is an AI partner that
the daemon's modules run for a person over a long time; the app is where the person works with it. It shows what the daemon's
modules say, and it is one of the places where a person approves things: permission cards, secret use,
settings, pairing. The rules it keeps:

- **It decides nothing by itself.** Every fact on the screen is a module's reply, and every change is an
  operation sent to a module. The module checks who asks and whether it is allowed. The app is not the
  boundary; the daemon and its modules are.
- **A press approves exactly what is shown, once.** Every change a person makes passes one input gate
  (`src/gate.rs`, with its rules in `crates/wire/src/gate.rs`). It accepts only a press on the
  control itself, after the window has been active and unmoved for half a second, and lets through
  only the operation that was on the screen, within ten seconds. Where a press opened a system picker,
  only that picker's answer can spend it, once, within ten minutes; a passkey window's answer likewise
  seals only within the request's ten minutes (`docs/writes.md` has the rules for each dialog). A repeating
  key, a double click and a click that only brought the window forward count as no press. A press that
  came through the accessibility interface passes only after the person has confirmed exactly that
  change to the computer, with the few exceptions named below. A few steps the app takes by itself, such
  as opening again after CortexKit restarted, pass no gate; `docs/writes.md` lists them.
- **Nothing is sent twice by itself.** The app repeats a write only where the module takes it at most
  once under its first id, or where the first try certainly took nothing. `docs/writes.md` lists those
  cases.
- **It has no door for other programs.** It has no link type of its own and opens no network port. Its
  command line can open sample data, or a window that only looks: that one sends nothing and saves nothing.
  One flag, `--pages`, shows the pages made by a Fonso on Windows too, where they are off because the
  system web view's isolation there hasn't been measured yet.
- **Pages made by a Fonso are cut off.** An HTML page is shown in a fresh system web view that reaches
  nothing of the app or the daemon. A page whose Fonso has no network access loads only the files sealed
  with it. One with network access can also load from the internet, but not from an address of this
  computer or its network; a public name that leads to such an address isn't caught. WebRTC and device
  permissions are refused.
- **PDF files are read in a separate program** with a memory limit and a time limit, so a broken file
  can end that program and not the app. The program has no sandbox of the
  operating system around it.
- **Alfonso's own internet connections check the built-in certificate list first.** Only an unknown
  issuer calls for checking the computer's certificate list; a wrong name or an expired certificate
  is still refused. Someone who can add a certificate to the computer's list can read Alfonso's
  sign-in traffic.

## What it does not defend against

- **Programs running as the same user.** They can read the daemon's connection file, the app's settings
  and drafts, your other open files and the screen, and they can stop or remove CortexKit. What a module
  doesn't give them is an approval, a saved key or a permission: for those it needs the Alfonso that the
  daemon recognised, or your own answer to "Verify it's you". Separate user accounts are the boundary
  for everything else.
- **Programs that press buttons for you.** A program that may control your screen can press Alfonso's
  controls as you can: on macOS only one you allowed under Accessibility, on Windows and Linux any program
  in your session. When a press comes through the accessibility interface, Alfonso has the computer ask
  you before it changes anything. The question says what was pressed, and after your answer the press has
  to be made again. The exceptions are few and listed with their reasons in
  `crates/wire/src/gate/unasked.rs`: what asks you to "Verify it's you" anyway, what only touches
  Alfonso itself, which includes a restart that puts a waiting update of Alfonso in place, and, while
  there is no connection to ask through, starting or setting up CortexKit, which such a program could do
  without Alfonso. Two more presses decide nothing and are not asked about either: Check again on a
  permission whose answer was cut off, which sends your own signed answer once more, and Cancel while
  Alfonso pairs with another computer. A program that is allowed to imitate your
  mouse or keyboard itself can't be told from you, and is not asked about. What asks you to "Verify it's
  you" can't be answered that way either.
- **A changed copy of the app.** On macOS the daemon recognises the released app by its code signature,
  on Windows and Linux by having started it itself. A program that a person starts instead of Alfonso can
  look like it.
- **A compromised daemon or module.** The app shows what they say.
- **What a Fonso does with an approval.** The app shows the request as the module describes it.

A development build runs as an ordinary local program. CortexKit doesn't treat it as Alfonso until you
trust it with `ck app trust`, and that asks you first. Trust only a build that you made yourself or whose
maker you know: a trusted build can answer approvals for you and change ordinary settings. Turning
Settings protection on or off in the app requires a released copy. Every program that runs under your account can
reach your own CortexKit.

Test keys under `fixtures/` are made for the tests and open nothing.
