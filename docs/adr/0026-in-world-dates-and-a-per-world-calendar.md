# Events and Edges carry in-world dates on a per-World calendar

status: pending

Not built yet; planned for v1.5+. Until then, eras are free-text labels and nothing orders events.

A World defines an ordered list of Eras and, optionally, a calendar (year numbering, month names). A Node, typically an event, may carry an in-world date: an Era, an optional year within it, and a precision (exact, about or unknown). Fuzzy dates are first-class because most lore is vague ("about 3,000 years ago"). An Edge in the `past` Time State may carry an "until" date (ADR 0004). Dates order by Era order, then year, and never by real time. A Node without a date is simply unplaced. The canvas gets a timeline built from these dates.

Until then, eras are free-text labels on a Node (the README's "Age of Ash"). A World that wants grouping can also model an era as a Node with a "happened during" Edge from each event, which groups events but gives no order within an era; that is the gap this decision closes.

Per-Edge version history stays deferred and ships with this calendar work.

The date is one optional field available on every Node, the same shape for all, so it does not make Nodes typed (ADR 0003). A Node's date is not an Edge's "until" date.

## Known gaps

- "About 3,000 years ago" is relative to now. The World needs a "now" (a date setting) for relative dates, and the ordering of an Era that counts down or restarts its numbering is not decided.
- Reordering or deleting an Era that has dated Nodes needs a rule.
- Whether a Session Log Node takes an in-world date, since its natural order is the real order of sessions, is undecided.
- An Edge can carry only "until", not "since", so "ruled from X to Y" cannot be expressed. That waits for per-Edge versioning.
