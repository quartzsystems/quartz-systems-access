# Connecting to QS/400

QS/400 Access for Desktop reaches a QS/400 system on two kinds of port, both
set on the **Ports** tab of the system's properties (System Configurations >
Edit...):

| Port | Default | Used for |
|---|---|---|
| Telnet | 23 | 5250 display and printer sessions (TN5250E, RFC 4777) |
| Telnet (TLS) | 992 | The same, when **Use TLS for all connections** is ticked |
| QAP | 2320 | Everything else: sign-on, password changes and every function on the system |

The program's own Help has the same ground window by window: **Help > Help
Topics**, or F1 in any window (see [Help](#help)).

## Functions and QAP versions

Each function works on a system from the QAP version that defines it. The
task pane dims a function the selected system's version does not have, with
`QAD5001` as the reason:

| QAP version | What |
|---|---|
| 1 | Sign On, Change Password, Sign Off and Verify Connection |
| 2 | Run Command (`Command`), the password expiry warning (`PasswordStatus`), 5250 automatic sign-on by ticket (`TelnetTicket`) |
| 3 | Printer Output (`Spool`) |
| 4 | Run SQL, Schemas and Data Transfer (`Sql`); a connection of its own per window (`Attach`, `JobInfo`) |
| 5 | Integrated File System (`Ifs`) |
| 6 | Messages (`Messages`) |

5250 display and printer sessions need no QAP version: they use Telnet. The
5250 Console and Control Panel entries (the service console, which is not
QAP) are not available yet and report `QAD0001`.

## QAP

QAP, the Quartz Access Protocol, is how the program talks to QS/400 for
everything except 5250 sessions. Its specification is
[`qap-protocol-spec.md`](qap-protocol-spec.md), a read-only copy of QS/400's
`docs/QAP.md` at the commit the workspace pins; its first line names that
commit. It is never edited here: a change goes to QS/400 first, and the copy
is refreshed in the same commit as the re-pin (`ci/spec-mirror.sh` checks
both).

- **Versions.** The program offers QAP versions 1 to 6, and the server
  picks the highest both speak. Version 2 adds Run Command (the `Command`
  service: run, check and describe CL commands), the password expiry
  warning (`PasswordStatus`) and 5250 automatic sign-on by ticket
  (`TelnetTicket`). On a system whose QAP server speaks only version 1,
  those are disabled, with `QAD5001` saying which version they need and
  which the system has; nothing of version 2 is ever sent to it, and
  sign-on and everything else work as before. Version 3 adds Printer
  Output (the `Spool` service), likewise disabled with `QAD5001` on a
  system that speaks only version 1 or 2. Version 4 adds Run SQL, Schemas
  and Data Transfer of tables (the `Sql` service, on connections attached
  to the session), and version 5 the Integrated File System window and
  file transfers (the `Ifs` service), and version 6 Messages (the
  `Messages` service), watches of message queues and spooled files that
  report changes as they happen, and `Stat`, a file's change count; each
  is disabled with `QAD5001` on a system older than the version it needs,
  and Printer Output and the editor work there as before.
- **Requests side by side.** One connection carries every request of a
  system's session. The server runs commands one at a time, in the order
  they came, and everything else beside them, so a reply can come back
  before one asked earlier: each is matched to its request by ID. Short
  requests time out; a command that runs and a spooled file being read run
  until they end or are cancelled, and nothing cancels them by itself.
- **Watches (version 6).** The shared connection watches the profile's own
  message queue, `QSYSOPR` when chosen, and what each Printer Output window
  lists. Watches only look: a 5250 session holding a queue in break mode
  keeps it. They end with their connection, so after a resume or a new
  sign-on the program watches again and lists what arrived meanwhile, each
  message once.
- **TLS 1.3 only.** QAP has no plain mode and no older TLS version. A
  connection that cannot agree on TLS 1.3 fails with `QAD4054`.
- **The server's certificate.** The QAP server presents the certificate
  assigned to application ID `QS400_ACCESS_SERVER` in the system's
  certificate manager, and refuses to start until one is assigned. A
  certificate this computer does not trust is shown in **Certificate Not
  Trusted** (`QAD1011`), as for 5250 sessions over TLS; **Trust for this
  system** adds it to the system's CA list (the **Security** tab, and
  [Certificate Management](#certificates)).
- **Starting the server.** On the system, `STRTCPSVR SERVER(*QAP)` starts it
  and `ENDTCPSVR SERVER(*QAP)` ends it. `CHGQAPA` sets whether it starts with
  TCP/IP (`AUTOSTART`), its port (`PORT`, 2320 unless changed) and how long a
  session may wait without a connection (`IDLETIMO`). A server that is not
  started, or not on the port configured here, gives `QAD4053`.

## Certificates

Every TLS connection checks the certificate the system presents: each QAP
connection, and 5250 sessions when **Use TLS for all connections** is ticked.
A certificate is trusted when it was issued by a certificate authority in the
operating system's certificate store or in the system configuration's own CA
list, or when the certificate itself is in that list (which is how a
self-signed certificate is trusted, by **Trust for this system**). Each
system has its own list, and nothing turns the check off.

Only the system proves who it is with a certificate. The user signs on with a
user ID and password, so no client certificate or private key is used, by QAP
or by Telnet TLS, and there are none to manage.

**Tools > Certificate Management...** (also in the task pane's Management
group) lists every certificate in any system's CA list, one row each:
Subject, Issuer, Valid from, Valid to, SHA-256 fingerprint and **Trusted
for**, the systems that trust it. Times are UTC. A certificate that has
expired says **Expired** in red; one with 30 days or fewer left shows the
date and the days left.

| Action | What it does | Message |
|---|---|---|
| **View...** | Every field, the PEM text, and **Copy** for all of it | |
| **Import...** | Reads a PEM file (one certificate or several) or a DER file, and adds each certificate to the CA lists of the systems you tick | `QAD0040`; `QAD0043` for a file with no certificate; `QAD0044` asks before an expired one |
| **Export...** | Writes the certificate as a PEM file | `QAD0042` |
| **Trusted for...** | Ticks and clears the systems that trust it | `QAD0040`, `QAD0041` |
| **Remove** | Takes it out of every system's list, after naming the systems that will stop trusting it | `QAD0041` |

**View...** also shows the alternative names (the host names and addresses
the certificate is good for), the public key, the signature algorithm and
whether the certificate is a certificate authority's.

It edits the same lists as the **Security** tab of each system's properties,
which lists that one system's certificates by subject and Valid to date, with
**Add...** (a PEM or DER file, kept as a reference or embedded), **Remove**
and **View...**. Each shows what the other changes at once. While System Properties is
open for a system, changes to that system's list are kept by its **OK** and
dropped by its **Cancel**, wherever they were made; changes to other systems'
lists are saved as they are made. A list may also refer to a certificate file
(PEM or DER) instead of holding the certificate: the file is never changed,
and removing one of its certificates replaces the reference with the file's
other certificates, kept in the configuration.

The **This computer** tab says how many certificates the operating system's
store supplies. They are trusted for every system and are managed by the
operating system, not here; the program reads the store when it first makes a
TLS connection.

## Signing on

Select the system in the task pane, then **Actions > Sign On...**. The status
bar shows *system: Signed on as PROFILE* once signed on.

- The system applies the same checks as its 5250 sign-on display: the limit
  of sign-on attempts (`QMAXSIGN`) and what happens when it is reached,
  disabled profiles, profiles with password `*NONE`, and expired passwords.
  Each attempt is audited as a display sign-on would be.
- When the system refuses, its own message is shown as it sent it, with its
  message ID (for example `CPF1107`); **Details...** shows its second-level
  text. The status bar and the log carry `QAD4021` with the same text.
- An expired password (`QAD4022`) offers **Change Password...**, which changes
  it and signs on in one step.
- Passwords are never saved and never written to the log, and neither is the
  session's token. Password fields are cleared as soon as they are read. The
  Connection tab of a system configuration keeps only a **Default user ID**,
  which the Sign On dialog starts with.
- One sign-on per system per run. The first task that needs a system signs
  on (or **Actions > Sign On...** does), and every task after it shares that
  QAP session and its connection, each request with its own ID on it. A
  dropped connection resumes the session quietly. QS/400 answers a
  connection's requests in the order they arrive, so while one task's
  command runs (a `DLYJOB`, say), another task's request on the same system
  waits for it to end. The program asks for a sign-on again only when the session is
  gone: `SessionExpired` or `TCP1A53` on resume, or `SessionEnded` from the
  system.
- Releases before systems file version 4 could save passwords in the
  platform credential store. The first start after the upgrade deletes them
  and logs how many: on Windows from Credential Manager; on Linux with
  `secret-tool` (libsecret) when it is installed. Without it the log says so,
  and any left can be removed with the desktop's password manager (service
  *Quartz Systems QS/400 Access*).

## Run Command

**Run Command** in the task pane's General group opens a window for the
selected system, signing on first if this program has no session on it.
It needs QAP version 2; on an older system the window says so (`QAD5001`)
and only Close works.

- **Command line.** Type a CL command, in the system-output font. Up and
  Down recall the last 50 commands run on that system (kept in
  `settings.toml`); a command that gives a password parameter
  (`PASSWORD(...)`, `NEWPWD(...)` and the like) is never kept, and the log
  shows such values as `*`. Enter runs the command.
- **Run** runs it in the session's connection job, `QAPCNN` in `QUSRWRK`,
  as the signed-on profile with its job description's library list. The
  results show the command, then every message it sent, oldest first, as
  the system sent them; the job line shows the job's name, user (the job's
  own, `QUSER`) and number. Each run adds to the results until **Clear**.
  The Severity column is the system's two digits; from 20, an error on
  the system's scale, the message's ID is red. Select a message's ID for
  its second-level text.
- **How it ended**, on the status line: `QAD5010` completed, `QAD5011`
  ended with an error (the escape message is the last one listed),
  `QAD5012` cancelled, `QAD5013` not found. Not authorized shows the
  system's escape message itself. A command that can only run
  interactively ends with an error and the system's escape message.
- **Cancel** ends the command while it runs (a program or `DLYJOB` ends
  where it is; a command the system carries out in one piece finishes
  first). The results list what the command sent before it ended, the
  cancel's own message (`CPF1907`) last, with the job.
- A command runs for as long as it takes: no timeout cancels it, and other
  tools on the same system go on meanwhile.
- **Its own connection** (QAP version 4). Each Run Command window has a
  connection of its own to the system, attached to the session without a
  new sign-on: commands run and are checked in its own job, with its own
  library list and `QTEMP`, so a long command never waits behind, or holds
  up, another window. The title and the job line name the job, and the
  status line says so when the window opens (`QAD7001`). A session has at
  most 16 connections; one more is refused with `QAD7003`. Closing the
  window closes its connection and ends its job; it never signs off. A
  command whose connection is lost is not run again (`QAD7010`). When the
  session ends (a sign-off, or an operator ending one of its jobs), the
  window shows the system's message and offers **Sign On...**. On a system
  before version 4, commands run on the session's shared connection, as
  before (`QAD7002`).
- **Check** checks the command without running it and lists the check's
  messages; `QAD5020` when it has errors.
- **Prompt** (F4) builds the command from its definition, below.

### Prompt

Prompt (F4, or the Prompt button) asks the system for the command's
definition (`DescribeCommand`, with any `CHGCMDDFT` defaults applied, as F4
on a 5250 display shows them) and shows it as a form titled with the
command's text and name. Definitions are kept for the rest of the session.
Values already typed on the command line are filled in.

- One row per parameter: its prompt text, keyword and a value field as long
  as the value may be, with the default filled in. Special values and the
  values allowed are in an editable list. Required parameters are in bold.
- A qualified name's parts (name, then library) are indented rows under the
  parameter; a parameter made of elements shows them as a group of rows. A
  parameter that takes a list shows one value and a **+** button for
  another, up to the most it takes.
- **Additional Parameters** (F10) shows the parameters the system keeps
  out of the first view. Constants are never shown.
- **?** on a row, or F1 in its field, shows that value's help; **Help** shows
  the command's. QS/400 ships no help text for commands yet, so these show
  the prompt text and the values allowed, with a note that no help is
  available.
- **Show Command String** writes the command the form makes: only values
  that differ from their defaults, in the definition's order; a qualified
  name as `LIB/NAME`, without the library when it is the default `*LIBL`;
  elements in parentheses; list values separated by blanks; text quoted
  where CL needs it.
- **OK** checks the command first (`CheckCommand`). Errors are listed in the
  dialog with `QAD5020` and it stays open; a command without errors goes to
  the command line, ready to run. **Cancel** keeps nothing.
- The parameters scroll inside the dialog; it never grows past the screen.

## Run SQL

**Run SQL** in the task pane's Database group opens a window for SQL
statements on the selected system, signing on first if this program has no
session on it. It needs QAP version 4 (the `Sql` service); for an older
system the link is dimmed and the window does not open (`QAD5001`). Every
Run SQL window has a connection of its own, attached to the session, with
its own job: its title names the system and the job (`QAD7001`), and a long
query in one window holds up no other window, Run Command, or Printer
Output.

- **The script.** Statements in the system-output font, separated by `;`
  (a `;` in a string, a delimited identifier, a comment or a `BEGIN … END`
  block does not count, so a procedure, function or trigger with its body
  is one statement). The status bar shows the cursor's line and column.
  **Run Statement** (Ctrl+Enter, and the Run button) runs the selection's
  statements, or the one at the cursor when nothing is selected, **Run
  Selected** (Ctrl+Shift+Enter) the selection's, **Run All** (F5, and its
  button) every one, stopping at the first that fails when **Stop at First
  Error** is on. Each run first clears the last run's results and
  messages.
  **File** opens and saves `.sql` files and lists the recent ones; **Run >
  History** lists the last 100 statements run on the system (kept in
  `settings.toml`, never one that names a password).
- **Options.** The default schema (chosen from the system's schemas, or
  typed), SQL or System naming, and the commit level: None (the default),
  Read uncommitted, Read committed, Repeatable read or Serializable.
  **Commit** and **Rollback** are enabled under a commit level. While
  changes are uncommitted the level, naming and schema cannot change: the
  program first asks to commit, roll back or cancel (`QAD7021`), as it does
  when the window closes. Open results stay open across Commit and
  Rollback.
- **Results.** A tab per result set. Column headers are the SQL names; the
  label and type are their tooltip. Rows come 500 at a time, with **Fetch
  More** and **Fetch All**; NULL is a grey `-`. Decimals show exactly, to
  their column's scale; dates, times and timestamps in your job's date
  format and separators, a timestamp to its precision (up to 12 digits);
  BOOLEAN as TRUE or FALSE; binary data and CCSID 65535 character data as
  hex (`X'C1C2'`), or the latter as text when **Options > Show CCSID 65535
  Data as Text** is on (kept per system). **Edit > Copy Cell** and **Copy
  Row** (also on a right-click) copy tab-separated text.
- **Messages.** Every statement's message as the system sent it, with its
  ID, SQLSTATE and SQLCODE, the rows changed (`QAD7020`) or fetched, and
  the time it took; a double-click shows its second-level text.
- **Cancel** ends the statement or fetch in flight. The rows that came
  before stay, the tab and status bar saying the result is incomplete
  (`QAD7011`); they can still be copied.
- **Lost connections and ended sessions.** Closing the window closes its
  connection (uncommitted changes are rolled back unless you commit them
  when asked); it never signs off. If the connection is lost, the window
  keeps what it shows, marks the result incomplete, and says the statement
  must be run again (`QAD7010`): the next run attaches a new connection.
  Nothing is ever run again by itself. If the session ends (a sign-off, or
  an operator ending one of its jobs), the window shows the system's
  message and offers **Sign On...**.

## Schemas

**Schemas** in the task pane's Database group shows a system's catalog on the
session's shared connection. It needs QAP version 4; for an older system the
link is dimmed (`QAD5001`).

- **The tree.** The system; its schemas, matching the **Schema pattern** (an
  SQL `LIKE` pattern), 100 at a time with **More schemas...** for the next;
  in each schema its Tables, Views, Aliases, Physical files and Logical files,
  read when opened, 100 at a time; and in each of those its columns.
- **The right pane.** A table's columns (Name, Label, Type, Length, Scale,
  Nullable, CCSID), or the selected schema's or column's properties.
- **Actions** (the menu, the buttons, or a right-click): **View Data** opens
  Run SQL on `SELECT * FROM schema.table`, its first 1,000 rows; **Copy
  Name** copies the qualified name; **Transfer Data from...** and **Transfer
  Data to...** open Data Transfer with the table set.
- A table the profile may not read shows the system's message, as it sent it
  (`SQL0551`), when its columns are opened; the catalog still lists it.

## Data Transfer

**Data Transfer** in the task pane's General group moves rows between a
system's tables and files on this computer. It needs QAP version 4 (the
`Sql` service); for an older system the link is dimmed (`QAD5001`). Every run
has a connection of its own, attached to the session, closed when the run
ends; it runs with a progress dialog (rows and time) and **Cancel**, and ends
with a summary: `QAD7030` complete, `QAD7032` cancelled, and failed as
`QAD7036` from the system (with the reason; the output file is as it was) or
`QAD7031` to the system (with the row and its line in the file).

### From the system

- **Source.** A table (type the schema and table, or **Browse...** the
  system's catalog) with an optional Where clause, or an SQL query; **Check**
  prepares the query on the system without running it and lists its columns.
- **Columns.** **Get Columns** reads the source's columns. Choose those to
  write and their order (**Add**, **Remove**, **Up**, **Down**); none chosen
  writes them all. A row limit stops the transfer there.
- **Output.**
  - CSV or TSV: delimiter, quote, a header row of column names, and UTF-8
    with or without a byte order mark. NULL is an empty field and an empty
    string `""`, so they read back apart.
  - XLSX or ODS: the sheet's name and a header row. A value goes in a number
    cell only when the spreadsheet keeps it exactly (15 significant digits
    or fewer; a `DECFLOAT` only when it reads back the same), otherwise in a
    text cell: special values and long E notation are always text. BOOLEAN
    is a boolean cell, NULL an empty cell, and XLSX writes an empty string as
    the formula `=""`.
  - Fixed width: each column's width from its length, editable, numbers
    right-aligned, with a `Y`/`N` NULL indicator after each nullable column.
  - Dates, times and timestamps in ISO 8601 or the job's format; a
    timestamp keeps every fractional digit it has. The decimal point is a
    period or a comma. Decimals are written exactly, never through floating
    point. Binary data (and CCSID 65535 character data) is hex.
  - The output file, and what to do when it is there: replace it, ask, or
    append (CSV, TSV and fixed width).
- **Run.** Rows stream from the system to a temporary file beside the
  output, renamed into place at the end; a cancel or a failure deletes it,
  so the output is never left half written.

Run SQL's **Results > Export...** writes the result shown the same way, in the
format its file name's extension says.

### To the system

- **Input.** A CSV, TSV, XLSX or ODS file (with its sheet) or a fixed-width
  one, whether its first row has the column names, and a text file's
  encoding (UTF-8, UTF-16 or Windows-1252). **Preview** shows the first 50
  rows.
- **Target.** The table (type it, or **Browse...**), and **Append** or
  **Replace** (the table's rows deleted, then the file's inserted, in the
  same transaction under commitment control). Without commitment control
  the delete cannot be undone: the program says so before the run.
- **Mapping.** Each target column's source column, by name (**Map by
  Name**, the default with a header row) or by position (**Map by
  Position**), or chosen by hand; unmapped columns get their defaults. The
  grid shows the first value of each column that does not fit, from the
  preview (`QAD7035`).
- **Commit.**
  - One transaction (the default): the rows are committed at the end, and a
    failure keeps nothing. The report names the failing row, its line in the
    file, and the system's message (`QAD7031`).
  - Commit every N batches: a failure rolls back the batches not yet
    committed, says how many rows were committed, and offers **Resume from
    Row X** (`QAD7033`), X being the first row not committed (not the
    failing row). It is kept with the request.
  - A table that cannot use commitment control (`SQL7008`, for example one
    that is not journaled) stops the first run with the system's message and
    offers **Upload Without Commitment Control** (`QAD7034`). Without it a
    failure leaves every row before the failing one in the table, so
    **Resume from Row X** offers the failing row.
- **Run.** An `INSERT` is prepared once, then sent with as many rows a
  request as fit under 1 MiB, with progress and **Cancel**; a cancel is a
  failed run.

## Printer Output

**Printer Output** in the task pane's General group lists the spooled files
on the selected system, signing on first if this program has no session on
it. It needs QAP version 3 (the `Spool` service); for a system whose QAP
server speaks an older version the task pane shows the entry dimmed, with
`QAD5001` as its tip, and opening it says the same.

It is about spooled files on the system. A 5250 printer session's
**Received output** is different: that is output this computer received
through its printer device, kept here, and it is unchanged.

- **Filter.** User (`*CURRENT`, `*ALL` or a profile), Output queue (`*ALL`,
  or a queue from the system's list, or typed as `LIBRARY/QUEUE`), Status,
  Form type and User data; **Go** lists what matches.
- **The list** is fetched a page at a time (25, 50 or 100 rows,
  `[printer_output] rows_per_page` in `settings.toml`), with **Previous**
  and **Next**; the status bar gives the total (`QAD6001`). Columns: File,
  User, User data, Status, Pages, Copies, Form type, Output queue, Created
  and Job. A column heading sorts the page shown, not the whole list, and
  the status bar says so. Ready and Printing are green, Message is red.
- **Refresh** (F5) fetches the page in view again; **Auto-refresh** (Off,
  15, 30 or 60 seconds, 30 unless changed) does it only while the window
  is shown and not minimised. Both keep the selection and where the list
  is scrolled to. QS/400 sends no change events yet.
- **Open**, from the File menu, the toolbar, a double-click or the
  right-click menu. An SCS file opens in the viewer (below). A file of
  another kind (AFP, ASCII, line data) is asked for as PDF (text for ASCII
  and line data) and opened in this computer's PDF viewer from a temporary
  file, which is deleted when the program ends. QS/400 makes neither for
  such files today and says so with its own message (`TCP1A56`), which is
  shown as it sent it.
- **Save as PDF...**, **Save as Text...** and **Print...** read the file and
  lay it out as a 5250 printer session lays out the same data: the same
  page model, the print font (Courier Prime) and the same PDF. Print goes
  to a printer of this computer (the Windows spooler, or CUPS on Linux).
  `QAD6020` and `QAD6021` say where it went.
- **Hold** (immediately or at the end of the page), **Release**, **Delete**
  (after a confirmation listing every file) and **Move** (to a queue picked
  or typed, optionally to its top) act on every file selected: one request
  each, sent side by side. One file's result goes to the status bar
  (`QAD6002` to `QAD6005`), or the system's message is shown as it sent
  it; several files' results are listed in one summary with each refusal's
  message as the system sent it (`QAD6006`). On QS/400 a writer hands a
  whole file to its device at once, so the two kinds of hold stop it alike.
- **Properties** shows every field the system sends for the file.
- **Output Queues** (View menu or toolbar) lists the system's queues by
  library (`*ALL`, `*LIBL` or a name): queue, library, text, files, writer
  and whether it is held. A double-click opens Printer Output on that
  queue.

### Reading a spooled file

A file is read on its own thread, a batch of 25 pages at a time, each batch
written to a temporary file as it arrives: the status bar counts the pages
(`QAD6010`, the total from the first reply). **Cancel Reading** stops it:
the batch in flight is cancelled and whatever the system sends back for it
is discarded (`QAD6011`). A read has no timeout and nothing cancels it by
itself; other tools, Run Command among them, go on beside it on the same
connection. A file still being written cannot be read yet (QS/400's
`TCP1A57`, or `QAD6012`), and a reply larger than 64 MiB is refused, the
connection closed and the session resumed (`QAD6014`).

### The viewer

An SCS file opens in the viewer, which draws its pages from the same page
model, in the print font, each character where the PDF puts it. Page 1 shows
as soon as its batch arrives.

- **Fit Width** or **100 %**.
- **First**, **Previous**, a page number to type, **Next**, **Last**; Page Up
  and Page Down.
- **Find** searches the page text; every match on the page is highlighted
  and the current one is darker. **Find Next** (F3) goes on through the
  pages read.
- **Save as PDF...**, **Save as Text...** and **Print...** use what was read,
  once the read is complete. **Copy** (Ctrl+C) copies the text of the page
  shown.

## 5250 automatic sign-on

A display session can sign on by itself, without a password: **Sign on
automatically** in Session Properties (`auto_sign_on` in the `.qsd` file's
`[session]`, off unless set). It needs Telnet over TLS and QAP version 2;
otherwise the check box is disabled and says why (`QAD5030`, or `QAD5001`
with the version the system has).

- At each connect the session gets the system's QAP session (signing on
  first if this program has none) and asks it for a one-time ticket
  (`TelnetTicket`): 256 random bits for the signed-on profile, good for one
  sign-on within 60 seconds. A new one is asked for at every connect.
- The ticket goes where RFC 4777 puts the password: the session sends the
  user variable, the random-seed variable present and empty, and the
  password variable carrying the ticket as 64 hexadecimal characters. A
  password is never sent this way.
- The ticket is wiped once sent. It is never logged (the negotiation trace
  shows only that one was sent), and never recorded: recordings hold 5250
  records, not the Telnet negotiation.
- When the system will not sign the profile on automatically, the ticket is
  refused before the connection (`TCP1A55`, shown as the system sent it) and
  the session shows the sign-on display. The system decides with system
  value `QRMTSIGN`: `*VERIFY` or `*SAMEPRF` allow it; systems installed
  before QS/400 8306ec41 keep `*FRCSIGNON`, which turns it off.
- When the system refuses the ticket at the Telnet server (used, expired,
  not over TLS), it shows its sign-on display with no message; the session
  says so with `QAD4040`.
- Macros and Session Manager work as before: a macro that waits for the
  sign-on display waits in vain on a session that signs on by itself, so
  record such macros with automatic sign-on off, or from the first menu.

## Password expiry warning

After each sign-on, and each time a session is resumed on a new connection,
the program asks the system when the signed-on profile's password expires
(`PasswordStatus`, QAP version 2). When that is within the system's warning
period (`QPWDEXPWRN`), it shows `QAD4031` with **Change Password...**, once per
session. The expiry is the profile's last password change plus its interval
(`PWDEXPITV`, or `QPWDEXPITV` when that says `*SYSVAL`), counted on the
system's clock. A password that never expires, or a system on QAP version 1,
shows nothing.

## Changing a password

**Actions > Change Password...** changes the password of the signed-on profile
(its user ID cannot be changed in the dialog). Before signing on it changes
the password of the user ID entered and signs on. The new password is typed
twice; when the two differ nothing is sent (`QAD4027`). The system's password
rules decide whether the new password is accepted, and its message is shown as
sent. On a system with a password validation program, a refusal from that
program comes back as `CPF22C6`, shown as it is.

## When the connection or the session ends

- **A quiet close.** The program sends a keep-alive after a minute without
  traffic. If the system still closes the connection (it closes one after five
  minutes without traffic), the program reconnects and resumes the session
  without asking. A session waits for a new connection for the system's idle
  timeout (`CHGQAPA IDLETIMO`); after that, resuming fails and the program asks
  you to sign on again (`QAD4026`).
- **A dropped connection.** When a connection closes under a request (the
  network drops it, or the system closes it without a word), the program
  resumes the session on a new connection and sends the request once more
  only if it changes nothing: a list, a spooled file read (the batch that
  was cut off), system information, the password status, a command's
  description or check, or the job's name. A command, a hold, release,
  delete or move, and anything else that changes something is never sent
  again: its window says the connection was lost, and you decide. Every
  close is logged, with the reason as the program saw it.
- **An operator ends the session.** The program shows `QAD4024` with the
  system's message and offers **Sign On...**.
- **The QAP server ends.** The program shows `QAD4025` with the system's
  message. Every session on the system ends with the server; nothing
  reconnects by itself. **Reconnect** connects again and asks you to sign on.
- **Actions > Sign Off** ends the session (`QAD4028`). Closing the program
  without signing off leaves the session on the system until its idle
  timeout.

## Verify Connection

**System Configurations > Verify...** checks the selected system's connection
and shows each check as **OK**, **Failed** or **Skipped**, with a detail.
Double-click a failed check for its message. The checks, in order:

| Check | Fails with |
|---|---|
| Name lookup: the system's name (or its fixed IP address) resolves | `QAD1003` |
| Telnet port: a TCP connection to the Telnet port | `QAD1002`, `QAD1004` |
| Telnet TLS port: a TLS handshake and certificate trust, when the system uses TLS for 5250 sessions; skipped otherwise | `QAD1010`, `QAD1011` |
| QAP port: a TCP connection to the QAP port | `QAD4053`, which says the server may not be started (`STRTCPSVR SERVER(*QAP)`) or may refuse to start until a certificate is assigned to `QS400_ACCESS_SERVER` |
| QAP TLS 1.3 and certificate: the handshake and certificate trust | `QAD4054`, which says the server accepts TLS 1.3 only; `QAD1011` |
| QAP Hello: the protocol version, system name and release | `QAD4055`, `QAD4060` |
| Test sign-on (optional): signs on with the user ID and password entered, then signs off at once; skipped when no user ID is entered | `QAD4021` with the system's message, `QAD4022` |

A check that cannot run because an earlier one failed is skipped. At the end
the status line shows `QAD4050` (everything passed), `QAD4051` (only the test
sign-on failed) or `QAD4052` (a required check failed). When a certificate was
not trusted, **Certificate Not Trusted** is offered, and the checks run again
if you trust it.

The test sign-on is a real sign-on. A failed one counts toward the system's
`QMAXSIGN` limit, which can disable the profile, and is audited like any
sign-on; the dialog says so beside the fields.

## Help

Help is built into the program: no browser is opened and no network is used.
**Help > Help Topics** (F1) in the main window opens it; F1 in any other
window or dialog, and a dialog's **Help** button, open that window's topic.
Two windows keep F1 for the system: in a 5250 display session it is the
system's F1 key (use **Help > Help Topics**), and in the Prompt dialog it
shows the system's help for the field.

The Help window has **Contents** (the topics as a tree) and **Search**
(topics whose title or text contains what is typed, as a plain substring)
on the left and the topic on the right, with **Back**, **Forward**, **Home**
and **Print...** (the topic as a PDF file) above. The Messages reference
topic lists every `QAD` message with its cause and recovery, made from the
catalogue when the program is built; the message ID in a message's
**Details...** opens its entry.

The topics are the Markdown files in `qsaccess/help/`, listed in
`contents.txt`. The build turns them into HTML and puts them in the binary,
and fails on a link to a topic or heading that does not exist, so a help
link cannot lead nowhere (`QAD0050` is what would say so).
