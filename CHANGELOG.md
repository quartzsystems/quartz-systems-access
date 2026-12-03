# Changelog

One section per release, newest first, headed with its version (the one in
VERSION) and date; a release's section is its GitHub release's notes. Work
not yet released goes under Unreleased, which `ci/version.sh prepare X.Y.Z`
turns into X.Y.Z's section (see docs/releasing.md).

Each section has the changes to QS/400 Access for Desktop, then the changes
to the public API of the crates other projects depend on by git (QS/400 pins
them to a commit) and removals of crates that were published here, under
each crate's name. Breaking changes are marked **Breaking**.

## Unreleased

## 1.3.1 (2026-12-03)

### QS/400 Access for Desktop

- Windows: the main window's task pane looks as it did before 1.3.0: a
  white pane with the System list at its top, a rule, and each group of
  tasks as a box under a tinted title that opens and closes it, its tasks
  as links with a bullet, highlighted under the pointer and with the focus.
  Tab and the arrow keys move through the titles and links, and Enter or
  Space runs a link. A dimmed task can be clicked again, and says why it is
  not available.
- Windows: the main window's toolbar is the tasks' pictures only, with no
  separator; a button's name is its tip.
- Windows: a menu has the column for check marks at its left only when one
  of its commands can be checked or marked. The other menus start their
  text at the menu's edge.
- Windows: windows open at the size they had before 1.3.0. Run Command,
  Run SQL, Schemas, Data Transfer, Messages, Printer Output, the IFS and
  others were about 16 pixels narrower and 38 shorter, because the frame
  and menu bar were taken out of their size. The main window's size is
  saved as before, without the frame.
- Windows: a list's last column takes the room the others leave, as
  before, so lists show no empty header after their columns and no
  horizontal scroll bar (the IFS's files, Transfers, Keyboard Map,
  Messages).
- Windows: a list's or tree's selected row is a blue bar whether or not
  the list has the focus, as before, rather than light grey.
- Windows: an editable box with a list (the prompt's) no longer shows its
  text selected when it opens.
- Windows: the main window's status bar parts have their old widths.
- Windows: the status bars show a connection in green and an error in red
  again, in every window.
- Windows: the IFS's and Printer Output's toolbars are pictures only, each
  button's name its tip, as before.
- Windows: System, Session and IFS Properties have Help in place of Apply,
  as before; Help opens the sheet's topic.
- Windows: read-only text of several lines (a message, a certificate, the
  installer's summary) is white, as before, rather than grey, and so is
  one turned off (Data Transfer's query); a text box shows its scroll bar
  only when its lines do not fit.
- Windows: lists and trees have the controls' own look again: a blue
  selection, no lines between the columns, and boxes with + and - in the
  trees.
- Windows: message boxes are laid out as before: the red ✕ or other
  picture beside text that wraps (a long path is no longer cut short),
  with its message ID under it. Message Details has a framed box for each
  section, sized to its text, and the message ID in bold.
- Windows: Help shows its tables with borders and a bold, centred header
  row again, its long tables across the page.
- Windows: the dialogs and windows have the spacing, sizes and emphasis
  they had before 1.3.0, among them Sign On and Change Password (the
  system in bold), Verify Connection, Keyboard Map, System Configurations,
  the macro editor, the property sheets, the certificate dialogs, Run
  SQL's result tabs and "Ln 1, Col 1", Schemas' column headers, the IFS's
  "Not authorized" note and its editor's yellow read-only band, Output
  Queues' status bar, Printer Settings' "Margins (inches)", the prompt's
  white parameter panel, About's picture, and Uninstall and Repair.

### qsa-win32

- New: `Painter::draw` (a surface drawn on a `Canvas`), `sunken_surface` (a
  surface with a sunken edge that other controls lie over),
  `Canvas::text_size` and `Canvas::focus_rect`, `Hwnd::focus_next`,
  `key_is_down`, and `metrics::highlight` and `metrics::highlight_text`.
- `Menu`: a menu that drops down has the column for marks only once
  `set_checked`, `set_radio` or `set_shield` is called for a command of it.
- **Breaking:** `WindowOptions::size` is the client area's size, not the
  whole window's.
- `ListView`: the last column fills the list, narrower or wider than it
  was given (`fit_last_column`, done whenever the list's size changes),
  and a selected row is drawn in the selection colour without the focus;
  so is a `TreeView`'s selected item.
- `Combo::editable`: the text is not left selected when the control is
  resized or given a font without the focus.
- New: `StatusBar::set_text_coloured` and `StatusBar::text`.
- Property sheets have Help (sent to the page as `Event::Help`) and no
  Apply.
- A read-only or disabled edit control of several lines is drawn on the
  window colour.

### qsa-ui

- New on Windows: `theme::colors::FIELD_BORDER`, `BORDER_LIGHT`,
  `TASK_HEADER`, `TASK_RULE`, `LINK` and `BULLET`, the task pane's.

## 1.3.0 (2026-12-01)

### QS/400 Access for Desktop

- Windows: every window and dialog is now one of the Windows common
  controls (version 6, per-monitor DPI aware), with the same menus, keys,
  fields and behaviour as before, and FLTK is no longer part of the
  Windows build. The entries below say what each window became. Linux is
  unchanged.
- Run SQL: Run (the button and Ctrl+Enter) runs the selected statements
  when there is a selection, and only otherwise the statement at the
  cursor; Run All has a button beside it. Clear Results is in the Results
  menu only.
- Run SQL: a `;` inside `BEGIN … END` no longer ends a statement, so
  `CREATE PROCEDURE`, `CREATE FUNCTION` and `CREATE TRIGGER` with SQL
  bodies, and compound statements, run as one statement. `CASE … END` is
  followed too, and `END IF`, `END LOOP`, `END WHILE`, `END FOR` and `END
  REPEAT` close nothing.
- Run SQL: each run starts by clearing the previous run's result tabs and
  messages. Messages from earlier runs were left in the list with their
  statement numbers starting again at 1, a failure in an earlier run made a
  later one say it ended with an error, and an earlier query's result tab
  and "rows fetched" line looked like the next statement's.
- Windows: the program's manifest asks for version 6 of the common controls
  and per-monitor DPI awareness (version 2), and allows long paths. FLTK
  asked for the same DPI awareness at run time, so nothing else draws
  differently.
- Windows: message boxes are the system's task dialogs, with the box's
  buttons and the error icon for an error, Enter on the default button and
  Escape on Cancel as before.
- Windows: the input box (New Folder, Rename, Rename Session, Other Queue,
  a macro's prompts) and Message Details are dialogs of the common
  controls. Message Details shows the sections in a read-only text box,
  each heading in bold, which can be scrolled and copied from; for this
  program's own messages Help opens the message's topic.
- Windows: Sign On and Change Password are dialogs of the common controls,
  with the same fields, checks and messages; F1 opens Signing On in Help.
- Windows: the main window is a window of the common controls: the same
  menus, a toolbar with the same tasks, the task pane as the System list
  and each group's tasks as links under its name, the welcome panel, and
  the status bar with the message, Messages waiting (a click opens
  Messages) and the system's status. A task the system's QAP version
  cannot do is dimmed, as before; the reason is no longer a tooltip on the
  link, and the task says it when chosen from the Actions menu.
- Windows: Printer Output's Move, Delete, Properties, Print and summary
  dialogs are dialogs of the common controls, and Output Queues is a
  window of them.
- Windows: Send Message is a window of the common controls, with the same
  recipient choice, message, Inquiry and the reply it waits for.
- Windows: Message Arrived is a window of the common controls. It still
  opens without taking the focus and flashes its taskbar button.
- Windows: Certificate Not Trusted and Run Macro are dialogs of the common
  controls.
- Windows: Data Transfer's progress dialog and table picker are dialogs
  of the common controls.
- Windows: the Macro editor is a window of the common controls, and its
  Step dialog a dialog of them; Pick from Screen still fills in the row
  and column.
- Windows: Prompt is a window of the common controls. Its parameters
  scroll in a panel, and F1, F10, "+" and "?" work as before.
- Windows: Certificate Management is a window of the common controls,
  and View and the choice of systems are dialogs of them.
- Windows: Messages is a window of the common controls, with the same
  menus, list (inquiries waiting in bold, a click on a heading sorting),
  detail, reply and status bar.
- Windows: Printer Output is a window of the common controls, with the
  same menus, toolbar, filter row, list (a right-click offers the actions)
  and status bar.
- Windows: the spooled file viewer is a window of the common controls; its
  pages are drawn in Courier Prime as before, in a pane that scrolls both
  ways.
- Windows: Data Transfer from and to the system are windows of the common
  controls, with the same tabs and fields.
- Windows: Schemas is a window of the common controls, its catalog in a
  tree view read a level at a time as before.
- Windows: Run SQL is a window of the common controls, with the same
  menus and keys, options row, script editor, result tabs and History.
- Windows: the IFS editor is a window of the common controls, with the
  same menus, Find and Replace.
- Windows: the Integrated File System window is a window of the common
  controls, with the same menus, toolbar, folder tree, list and transfer
  queue; files dropped on it from the desktop are uploaded as before, and
  Transfer Options is a dialog of them.
- Windows: Help is a window of the common controls, with the same
  Contents, Search, Back, Forward, Home and Print; a topic is shown in a
  rich edit control, its tables as columns.
- Windows: the 5250 Display is a window of the common controls, with the
  same menus, toolbar, keypad and status bar; the screen is drawn as before,
  pixel for pixel, and has every key first, the menus' shortcuts after it.
  Change Key in the Keyboard Map is a window of them too.
- Windows: the 5250 Printer is a window of the common controls, with the
  same menus, toolbar, state, Received Output and status bar.
- Windows: FLTK is no longer part of the Windows build. Every window is of
  the common controls, the program runs Windows' own message loop, and
  building it no longer needs CMake.
- Windows: Setup is a wizard of the common controls, with the same pages
  under a header band, and Uninstall and Repair ask in a dialog of them.
- Windows: Session Manager is a window of the common controls, with the
  same list (several rows at once, each kind's icon, sorting by a click on
  a header), Show filter, buttons and status line.
- Windows: Run Command is a window of the common controls, with the same
  command line (Cascadia Mono; Up and Down recall, F4 prompts, Enter runs),
  buttons, job line, results and status line.
- Windows: System Configurations is a dialog of the common controls, with
  the same list, buttons and status line, and so are Start 5250 Display,
  Start 5250 Printer, Printer Settings, Messages Options, Verify
  Connection, Load Keyboard Map and Keyboard Map.
- Windows: System Properties (and New System Configuration) is a property
  sheet of the common controls with the same four pages. A value OK cannot
  save opens the page it is on and says why in a message box; the Security
  page stays in step with Certificate Management as before.
- Windows: Session Properties is a property sheet of the common controls
  with the same two pages, General and Hotspots, and so is an entry's
  Properties in the Integrated File System window.
- Windows: the About box is a dialog of the common controls, with the
  program's icon and the product name in the heading font over the accent
  rule.
- Windows: a dialog opened with no window to centre on opens in the middle
  of the main monitor.

- QAP is pinned to QS/400 `ba88b53b` (was `7f82a43f`), which has the
  server's side of what Run SQL found: `QCMDEXC` fails when its command
  does, `CPYF TOFILE(*PRINT)` spools for the signed-on user, the
  `QSYS2.NETSTAT_*` services no longer fail at random with SQL0443,
  `schema.table.column` references, the built-in `QSYS2` services in the
  routine catalog, and `RUNSQL` sends the failing statement's message
  before SQL9010. The program still offers QAP version 6.

### qap-client

- **Breaking:** `Reply` has `version`, the version its connection's `Hello`
  agreed. An `SqlError` body is decoded for it (`SqlFailure::decode_for`):
  from version 13 it carries the position the database stopped at.

### qsa-win32

- New: safe wrappers over the Windows common controls (windows, dialogs
  built in memory, property sheets, task dialogs with buttons of their own,
  list views, menus and accelerators, toolbars, status bars, rich edit, file
  dialogs, image lists, capture for screenshot tests), from RustModem's
  `ui/win32`. `pre_translate` and `set_accelerators` let native windows run
  in another message loop (FLTK's, while both kinds are open).
- Besides RustModem's: `RichEdit::set_document` (text in pieces, each bold
  or not); `Event::StaticColour` (a static control's text colour, given up
  under a high-contrast theme); `Event::Help` (F1); `Font::heading`;
  `DialogTemplate::rule` (an owner-drawn control with no edge);
  `property_sheet_at` (a sheet opened on a given page);
  `DialogTemplate::note` (static text with an id that wraps);
  `controls::link`, `controls::rule`, `controls::canvas`,
  `controls::status_text`; `Key::Up`, `Key::Down`; `Font::with_face`;
  `ListView::create_multi`, `selected_rows` and `select_rows`;
  `controls::multiline_edit`;
  `Event::StatusClick`;
  `Canvas::text` and `Canvas::program_icon`; `Font::bold`; `Menu::choose`
  (a popup menu that returns the command); a page's Apply may
  refuse without the sheet changing page (`Reply::Value(2)`); a dialog with
  no owner opens centred on the main monitor (`DS_CENTER`).
- Also: `TreeView`; scrolling panels (`Window::panel`); `Surface`, a child
  window that shows a picture its owner paints and has every key first (the
  5250 display); `clipboard`; `runtime`, a message loop turned a turn at a
  time, with `awake` from any thread and one-shot timers; file dialogs that
  start in a folder and `open_files_in`; rich edit documents of formatted
  runs with links (`RichEdit::set_runs`, `Event::Link`); `Canvas::image`;
  `Hwnd::set_client_size` and `set_fixed_size`; `Event::Focus`; `beep`.

### qsa-ui

- `goldens::View`: a view is an FLTK window or a native window's capture;
  `Goldens::check` takes either. `MessageBox::view` gives a box's view.
- **Breaking:** on Windows the crate has no FLTK. The FLTK widgets
  (`controls`, `ListTable`, `StatusBar`, `Tabs`, `TaskPane`, `Toolbar`,
  `PropertyDialog`, `TerminalView` and the rest) are built elsewhere only;
  `theme::init` sets up the common controls, `MessageBox::run` shows a task
  dialog, and `goldens::View` has no FLTK window.
- New: `rt`, the event loop on either toolkit (`wait`, `awake`,
  `add_timeout`, `every`, the main monitor's work area, the clipboard);
  `keys`, keys and modifiers apart from a toolkit, with FLTK's codes;
  `terminal::native`, the 5250 display on a surface on Windows.
- **Breaking:** `terminal::KeyPress` holds a `keys::Key` and
  `keys::Shortcut` instead of FLTK's.
- **Breaking:** every function that opens a dialog takes its owner as
  `Option<&dyn Owner>` instead of `Option<&dyn WindowExt>`. `Owner` is
  implemented for every FLTK window and for `owner::Dyn` (a `&dyn
  WindowExt`) off Windows, and on Windows for `native::Native` (a window of
  the common controls).
- `InputBox::view`, `msgdetails::details_view` and `system_details_view`;
  on Windows the input box and the details dialog are dialogs of the
  common controls.

## 1.2.0 (2026-11-11)

### QS/400 Access for Desktop

- The release name always follows the version: the README, the documents and
  the scripts no longer name the first release where they mean this one.
  `ci/version.sh names`, run in CI, fails on a release name that is not
  `VERSION`'s, and `ci/version.sh prepare` rewrites the names written out.
- Certificate Management (the Management group and the Tools menu; it was
  listed as Key and Certificate Management and not available): every
  certificate trusted in any system's configuration, one row each, with its
  subject, issuer, validity, SHA-256 fingerprint and the systems that trust
  it. An expired certificate says Expired in red, and one within 30 days of
  expiring says how many days are left. View, Import (PEM or DER, for the
  systems you tick), Export (PEM), Trusted for and Remove. It edits the same
  CA lists as the Security tab of each system's properties, and the two
  stay in step while both are open. The This computer tab says how many
  certificates the operating system's store supplies. Messages `QAD0040` to
  `QAD0044`.
- A system's CA list may reference a DER certificate file as well as a PEM
  one.
- Help. **Help > Help Topics** (F1) opens a Help window in place of
  `QAD0001`: Contents (the topics as a tree) and Search (plain substring
  over titles and text) on the left, the topic on the right, and Back,
  Forward, Home and Print (the topic as a PDF file). There is a topic for
  each window and task, a keyboard reference with the default map, and a
  Messages reference with the cause and recovery of every `QAD` message,
  made from the catalogue. Help is part of the program: no files on disk,
  no browser, no network.
- F1 in any window or dialog opens that window's topic, and so does the Help
  button of the System Properties, Session Properties and file Properties
  dialogs and of Certificate Management. The windows with a Help menu
  (5250 printer session, Printer Output, Messages) have **Help Topics** on
  it. Two windows keep F1 for the system: a 5250 display session, where F1
  is the system's key and Help is **Help > Help Topics**, and the Prompt
  dialog, where F1 and Help show the system's help for the command.
- The message ID in a message's Details opens the message in the Messages
  reference.
- The main window's **Edit > Cut**, **Copy** and **Paste** are dimmed
  instead of reporting `QAD0001`: only 5250 Console and Control Panel still
  do.
- `QAD0050` (a help topic was not found; the build checks every link and
  every topic a window opens, so it should never be seen).
- `QAD1002` and `QAD1010` name the right tab for **Use TLS for all
  connections** (General, not Security).
- Everything saved in Documents is in one folder, **QS400 Access for
  Desktop**: session files in `Sessions`, printer output in `Printer Output`
  and Print Screen's PDFs in `Screens`. Earlier releases used `Quartz
  Access` for the first two and `QS400 Access` for screens. The first start
  moves what those folders hold into the one folder (a rename; a file whose
  name is taken there is left where it was, and nothing is overwritten),
  Recent Sessions and Session Manager's folders follow, and `QAD2012` says
  so.
- Certificate Management's View also shows a certificate's alternative
  names, its public key, how it was signed and whether it is a certificate
  authority's.
- The Security tab of a system's properties lists each certificate by its
  subject, with its Valid to date, instead of a file's path or "Embedded
  PEM". **Add...** takes a DER file as well as a PEM one and refuses a file
  with no certificate (`QAD0043`), **Remove** takes out one certificate, and
  **View...** shows what Certificate Management's View shows.
- The Macro editor's **Close** asks before unsaved changes are lost: Save,
  Don't Save or Cancel.
- A transfer from the system that fails reports its reason as `QAD7036`,
  and says the output file is as it was. It used to report `QAD7031` with
  "row 1 (line 1 of file)", whatever had gone wrong; `QAD7031` is now for
  transfers to the system only, where a row is refused.
- The Prompt dialog's help has **Help on Prompting**, which opens Help's
  topic on prompting; F1 and Help there still show the system's help.
- The XLSX format is listed as "XLSX workbook" in Data Transfer and in Run
  SQL's Export, without another vendor's product name; the clean-room check
  now refuses that name and product IDs of the other vendor's form.
- Releases carry build provenance: the release workflow asks GitHub for an
  artifact attestation of both installers, which `gh attestation verify`
  checks. `SHA256SUMS` is published as before, and the installers are still
  not code-signed. The README and docs/releasing.md say how to check a
  download both ways.

### qsa-net

- `x509::certificates_in` (the certificates in a PEM or DER file's bytes),
  `x509::is_certificate` and `x509::unix_time` (a time as `CertInfo` shows
  it, in seconds since 1970).
- `Trust::from_der`, and `tls::system_certificate_count` (how many
  certificates the operating system's store supplies).
- `x509::details` and `CertDetails`: a certificate's signature algorithm,
  public key, subject alternative names and whether it is a certificate
  authority's.

## 1.1.1 (2026-11-10)

### QS/400 Access for Desktop

- A click on a row of any list selects it: Session Manager, Printer Output,
  Messages, the Integrated File System, Run SQL's results and the rest.
  Double-clicks and the rows' context menus work with it.
- The main window's File menu has Recent Sessions once, as a submenu, with
  Exit last.
- Open menus and drop-down lists have more room between their outline and
  their items.

### qap-client

QAP versions 8 and 9 (drafts), for Code for QS/400; QS/400 pinned at
7f82a43f. QS/400 Access for Desktop does not use them and still offers
versions 1 to 6.

- `OFFERED_VERSION` (6), what `Options::default()` now offers instead of
  `proto::VERSION` (9 at this pin), and `Target::with_max_version` to offer
  more. An operation the agreed version does not define is refused before
  it is sent with `Error::Unsupported`, which names the version it needs.
- `Requests`, the request paths `Client` and `Attached` share, with
  `Client::request_here` (the connection open now, never a new one).
- `develop` (version 8's `Develop`): the `Develop` trait with
  `get_library_list`, `set_library_list` and `compile` sent as `RunCommand`
  is (the lane), the lists, `describe_object`, `read_member` (a split reply
  joined whole), `write_member` (the whole record list, sent in `pieces` of
  at most one frame each), the member commands, `WriteOptions` and
  `CompileOutcome`. `Compile` has no reply timeout (`runs_long`).
- `jobs` (version 8's `Jobs`): the `Jobs` trait with `list_jobs`,
  `all_jobs`, `job_log`, `hold_job`, `release_job` and `end_job`.
- `Client::list_routines`, `all_routines` and `list_indexes` (`Sql` 12 and
  13).
- `debug` (version 9's `Debug`): the `Debugger` trait, one method per
  operation, `start` handing back a `DebugSession` whose receiver gets
  `DebugEvent::Stopped` and `DebugEvent::DebugEnded` from the connection's
  thread.
- `retryable` also takes the version 8 lists, `DescribeObject`,
  `ReadMember`, `ListJobs` and `JobLog`.

## 1.1.0 (2026-11-04)

### QS/400 Access for Desktop

First release, V1R1M0, for QS/400 over QAP versions 1 to 6.

- 5250 display sessions over Telnet or Telnet TLS (TN5250E), with keyboard
  maps, the keypad, copy and paste, Print Screen, clickable function-key
  hotspots, macros, automatic sign-on by QAP ticket, and `.qsd` session
  files in Session Manager.
- 5250 printer sessions (`.qsp`) writing PDF or printing to a system
  printer, with spooled jobs, a test page and reconnecting.
- System Configurations with Verify Connection, Sign On and Change Password
  over QAP, one shared connection per system, and the password expiry
  warning. Passwords are never saved.
- Run Command with Prompt (F4), Printer Output with Output Queues and the
  spooled file viewer, Run SQL, Schemas, Data Transfer to and from the
  system with `.qdx` transfer requests and `qsaccess run`, the Integrated
  File System window with its transfer queue, editor and Properties, and
  Messages with Send Message, Message Arrived and the Messages-waiting
  indicator.
- Installers for Windows (just me or all users) and Linux (glibc 2.31 or
  later, root or user), with upgrade, repair, uninstall and a silent mode.

### tn5250

- **Breaking:** `negotiate::Request` has a new field, `auto_sign_on`: 5250
  automatic sign-on by a one-time QAP Telnet ticket (`AutoSignOn`, with the
  user and a `Ticket`), sent as the `USER` variable, an empty random-seed
  variable and the ticket as 64 hexadecimal characters in the password
  variable. `None` for no automatic sign-on, as before.
- `negotiate::Ticket`, `AutoSignOn`, `parse_is` and `encode_is_with_user`.

### qsa-net

- **Breaking:** `Transport` has a new method, `poll_reads`: a non-blocking
  socket whose reads wait a moment for data, as QAP's connections now read
  (a socket read timeout on Windows can fail with os error 997).
  `is_timeout` also takes os error 997 on Windows as no data yet.
- `info!`, beside `debug!`, `trace!` and `warn!`.
- **Breaking:** `TlsOptions` has a new field, `tls13_only`: offer TLS 1.3
  alone (QAP) instead of TLS 1.2 and 1.3 (Telnet).

### hostsvr-proto

- **Breaking:** removed. QS/400 Access talks to QS/400 over QAP
  (`docs/qap-protocol-spec.md`) instead of the host-server protocol. The
  crate stays in git history (last at `c8bff49`); nothing should pin it.

### pwsub

- **Breaking:** removed; last at `a5040f5`. 5250 automatic sign-on uses a
  one-time QAP `TelnetTicket` instead of a password substitute, so the DES
  and SHA-1 forms have no use. Its fuzz target and RFC 4777 vector fixtures
  went with it.
- Before that, in this release: removed `change`, `Change` and the
  `unverified-change` feature (the unverified change-password forms), and
  `Secret::from_vec`.

## Earlier (unreleased)

### pwsub

- First version: `Scheme`, `Seeds`, `Secret` (with `from_vec`),
  `substitute`, `telnet`, `user_id`, `Error`.
- `change` and `Change` are behind the `unverified-change` feature, off by
  default: the protected-password forms are not yet checked against a real
  system.

### hostsvr-proto

- First version: `frame` (`Header`, `Param`, `Frame`, `frame_length`),
  `mapper` (`Service`, `MapperRequest`, `MapperReply`), `message`
  (`HostMessage`, `from_frame`, `push_into`), `rc` (`ReturnCode`,
  `Class`), `wire`, `DecodeError`, `reply_id`.
- `wire::SIGNON_DATASTREAM_LEVEL` is 5: password levels 0 to 3, no level 4.
- The sign-on exchanges were never added.
