# Events and Edges carry in-world dates on a per-World calendar

Not built yet; planned for v1.5+. Until then, eras are free-text labels and nothing orders events.

A World defines an ordered list of Eras and, optionally, a calendar (year numbering, month names). A Node, typically an event, may carry an in-world date: an Era, an optional year within it, and a precision (exact, about or unknown). Fuzzy dates are first-class because most lore is vague ("about 3,000 years ago"). An Edge in the `past` Time State may carry an "until" date (ADR 0004). Dates order by Era order, then year, and never by real time. A Node without a date is simply unplaced. The canvas gets a timeline built from these dates.

Until then, a World can model eras as Nodes with a "happened during" Edge from each event. That groups events but gives no order within an era, which is the gap this decision closes.

Per-Edge version history stays deferred and ships with this calendar work.
