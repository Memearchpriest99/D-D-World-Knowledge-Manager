# In-world dates sit on a per-World calendar

status: built (calendar-and-timeline tickets 01 to 08 and 15; close-out ticket 14). The judgement calls as built are recorded at the end. Rewritten 2026-12-21 after a design review; the timeline canvas and the "as of" view are ADR 0031.

A World may define a calendar and then date its Events, Periods and Edges on it. Dates order by the calendar, never by real time. The calendar is opt-in: a World without one shows no date fields anywhere, and its free-text era labels stay as they are, with no automatic migration. Fuzzy dates are first-class because most lore is vague ("about 3,000 years ago").

## The calendar

Defined in Settings, from a preset (Earth-style with 12 months, a simple 12 x 30, or Blank).

- **Months** are an ordered list; each has a name and a length in days. A month may be one day long (a festival day) and may be flagged "outside the week", so it takes no weekday.
- **Week:** days per week, with optional weekday names. Weeks in a month are derived (length divided by days per week); a partial last week is allowed.
- **Leap rule:** at most one, "every N years, month X gains D days".
- **Years** form one continuous count. Years before the first Era boundary are allowed and negative.
- **Now:** the World has a present date, set by hand. It serves relative entry and answers "what is the date now" (ADR 0032).
- **Structure is fixed** for the whole timeline: month lengths, month count, leap rule and week length do not change from a date. A calendar reform that does is a known gap.

### Dated renames

The calendar holds a dated list of renames: a month or weekday, its new name, an effective date and an optional note ("Augustus names month 8 August"). A date always displays the name in force on that date, so year 50 can read "Sextilis" and year 60 "August". A date is stored as a month number, so a rename never changes a stored date. The DM may type either name when entering a date.

### Editing the calendar

Renaming is always allowed. Any edit that would invalidate a stored date (removing a month, shortening one below a used day, shrinking a leap rule) is refused and lists the Nodes and Edges affected, so the DM fixes them first.

### Turning the calendar off

Turning the calendar off is always allowed, even with Eras, dated Nodes, Edge dates, repeats and renames present. It refuses nothing and changes no stored data: the calendar's months, weekdays, present date, every Era and Epoch, every date and repeat, and every dated rename are kept exactly as they were. Only the calendar's on/off flag changes. While it is off, the World reads as having no calendar: date fields, Edge dates, the Timeline mode and the as-of scrubber are hidden, the Lore Assistant gets no timeline summary, and writes that need a calendar (dating a Node or Edge, repeats, Era dates) are refused. Turning it on again restores the same calendar and every date, and an undo or a Checkpoint restores either state.

## Eras and Epochs

An **Era** is a name and a start date. It ends where the next Era starts. The first Era is open at the start and the last at the end, so every date is in exactly one Era, and an Era is never stored on a date but derived. The Era list is ordered by date, so there is nothing to reorder. Deleting an Era hands its span to the previous Era (the first Era's span goes to the next). A boundary entered as only a year means that year's first day.

An Era boundary may be marked an **Epoch**: years count from it. An Epoch has a before and an after label, written by the DM and defaulting to "BE1/AE1", "BE2/AE2" and so on. Every Era has up to two notations from its edges, counted forward from its start Epoch (AE) and backward from its end Epoch (BE). The DM picks the primary one and the others show beside it. So Era 1 reads "500 BE1", Era 2 "12 AE1" and also "988 BE2", Era 3 "40 AE2". There is no year zero by default, so 1 BE1 is followed by 1 AE1; the DM can allow zero per Epoch. An Epoch is always an Era boundary. Ordering never uses a notation.

An Era may be a **secret Era**. It has a name, an optional one-line hook and an optional secret text (what really happened), under the same rule as a Node's secrets (ADR 0034); it is always sent to the assistant. Its span and name stay visible, drawn as a hatched band. The Nodes dated inside it are not hidden by that; each keeps its own secrets. Hiding the name is not offered. Who in the World knows the secret (ADR 0028) is a known gap.

## Dated Nodes: `Event` and `Period`

`Event` and `Period` are built-in Labels (ADR 0003) that gate the date fields. Only a Node carrying one of them has a date. A person's birth or a planet's formation is an Event Node joined by an Edge. A custom Label already named `Event` or `Period` is adopted as the built-in, keeping its Nodes (as in ADR 0030).

- **Event** is one day.
- **Period** has a start and an optional end; an empty end means ongoing. It need not relate to any Era and may span several.
- **Precision:** day, month, year, an "about" flag, or an unknown year (stored as no year, sorted after dated ones). A month-precision date sorts at the month's first day, a year-precision one at the year's first. Ties keep a stable alphabetical order. Nothing is stored as a range, and "about" does not widen it.
- **Entry:** one "In-world date" field on the card. "N years ago" is only an entry helper; it converts to an absolute "about" date when typed, so moving "now" never shifts stored dates.
- **Repeating:** an Event or a Period may repeat every N years (default 1) on the same month and day, until an optional end date. Its own date is the first occurrence. A repeating Period keeps its length, so a 6-day holiday is 6 days every year, and it may cross a year boundary. A Period with no end cannot repeat. Only fixed month and day are supported ("first Monday" is deferred). An occurrence falling on a day missing that year, such as a leap day, is skipped. Occurrences are computed, never stored.
- **Not dated:** Session Log Nodes order by the real order of sessions and take no date. A Historical Event Node made from a session Proposal keeps its own Label and gets no date; the DM adds `Event` and a date afterward.

## Edges: since and until

An Edge may carry a **since** and an **until** date, both optional, using the same picker, so "ruled from X to Y" can be said. These are two dates, not version history: per-Edge change history stays a separate later decision. Time State stays manual (ADR 0004) and still decides what the Time State filters hide. When it disagrees with the dates (a `current` Edge whose until is before the World's present date), the Edge editor shows a gentle warning and changes nothing. A `past` Edge keeps its rule of carrying an until. An Edge's dates are not a Node's date.

## Known gaps

- A calendar reform that changes structure from a date (the 1582 dropped days) is not supported.
- BC-style countdown Eras are not offered; counting backward is only through an Epoch's "before" label.
- "When an Audience learned a fact" (ADR 0028) is not expressed, since Edge dates say when a fact is true, not who knew it.
- Whether a `Historical Event/War` Node should also take `Event` automatically is undecided.
- Month-name rules beyond renames, and repeats like "first Monday", are deferred.

## As built (judgement calls)

- **Unknown year.** An unknown year is stored as no year (a NULL year, with the precision and "about" flag as usual). It sorts after every dated year and an open end with an unknown year counts as open. This is the stored form of the unknown-year option in Precision above.
- **Weekday renames.** Dated renames of weekdays are stored and listed, but no weekday is displayed yet, so a weekday rename has no visible effect until weekday display is built. Month renames are displayed.
- **The `enabled` flag.** Turning the calendar off sets only a flag on the calendar row (ticket 15). Its months, weekdays, present date, Eras, dates, repeats and renames are kept, and the World reads as having no calendar until it is turned on again. Turning on is refused only when a stored date would have no calendar to be read against.
- **Refusal list.** A calendar edit is refused with the Nodes, Edges, Eras and renames that it would break (ticket 08 and its carry-over in ticket 14). A month rename that names a removed month, or whose effective date the new calendar cannot hold, is one such blocker.
