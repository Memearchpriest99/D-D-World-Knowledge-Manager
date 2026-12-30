# The canvas gets a timeline mode and an "as of a date" view

status: built (calendar-and-timeline tickets 09 to 13; ticket 09 was the throwaway Khazan prototype, ticket 11 the filters and interaction). Built after the data model in ADR 0026.

## Timeline mode

A third canvas mode beside Graph and Tree, available only when the World has a calendar. It is a horizontal axis showing:

- **Era bands**, with secret Eras drawn hatched, **Epoch** markers and calendar-rename markers.
- **Events** as markers and **Periods** as bars, each Period in its own lane so overlapping Periods stack.
- **Repeating** Events and Periods as lighter repeating ticks, computed at day and month zoom, not as Nodes.
- An **Unplaced** tray, collapsed, for Nodes with the labels but no date.

Scale is linear inside each Era, but each Era has a minimum visible width, with a break mark between Eras, so a short Era is never a sliver. Zoom runs Era, year, month, day. The axis may be longer than the screen. A **Fit** toggle shrinks it to one screen; it is hidden when any Era would fall under its minimum width at screen width, and the axis then scrolls. A strictly proportional axis is not offered.

**What shows.** Every dated Node by default. The Label chips filter it, and a "Neighbours of the focus Node" switch limits it to the focus Node's 1-hop neighbourhood. Nodes within a few pixels stack into a count badge that expands on click. Edges are not drawn in this mode in the first slice.

**Interaction.** Click selects a Node and opens its card; double-click makes it the Graph focus. Dates change only on the card, with no dragging, so precision, the "about" flag and undo stay simple. Selection and the tray work from the keyboard.

**Before the ticket.** A throwaway prototype on Khazan checks the layout, the Fit rule and the stacking before the timeline ticket is written.

## The "as of a date" view

A date scrubber for Graph and Tree mode, off by default and shown only when the World has a calendar. Given a date:

- An Edge shows if its since is on or before the date and its until is on or after it; an open end counts as open. An undated Edge always shows.
- An Event is hidden if it is after the date, a Period if it does not cover the date. A Node without these Labels is hidden only when it has Edges and none of them shows at the date, so a Person whose only Edge ended before the date is hidden with it. A Node with no Edges always shows, and so does one that still has a shown Edge. This is the same rule the audience "View as" applies (ADR 0028).
- Hidden or ghosted follows the same app preference as the audience "View as" choice (ADR 0028), and the two filters combine.
- The World Agent answers "who lives in Erebor in year 500" from the same filter (ADR 0032); until that lands, the current Lore Assistant does not.

Time State (ADR 0004) is unaffected: the date drives only this view.

## Assistant context

The Lore Assistant gets a small, always-in-context timeline summary, as World Rules do (ADR 0027): Era names, hooks, Epoch labels and date ranges, plus the World's present date. A secret Era's DM Secret goes in only when the conversation's "include secrets" toggle is on (ADR 0012). It adds no embeddings.

## Amendment (DM, 2026-12-30)

The "as of" filter stays on the canvas. The World Agent does not use it: it is given the dates and works out the answer (ADR 0035).

## Known gaps

- Edges are not drawn on the timeline.
- Dragging a date is not offered.
- "As of" cannot say what an Audience knew at that date (ADR 0028).
- The "Neighbours of the focus Node" switch uses only the first neighbourhood batch, so a truncated neighbourhood is ignored.
- An expanded badge stack overlays the Periods lane.
