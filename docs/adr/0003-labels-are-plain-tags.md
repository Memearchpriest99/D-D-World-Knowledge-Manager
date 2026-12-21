# Labels are plain, user-extendable tags

status: completed

A Node has one or more Labels stored in a join table, and every Node shares the same index-card shape. Labels carry no required fields and no behaviour, except that built-in Labels such as `Session Log` are recognised by name. `Event` and `Period` (planned, ADR 0026) are built-in Labels that gate in-world date fields; a Node without one has no date. Users may create their own Labels. This is deliberately not a per-class schema: it keeps relabelling free (Town to City) at the cost of no per-class validation. Typed fields (an Element or Government field per Node, say) were reviewed against a large setting and declined for now: use Labels (such as one per element) and trait bullets, and reopen this only if a World cannot be modelled without them.

## Rename, delete, and at least one Label

Custom Labels can be renamed and deleted; built-in Labels (`Session Log`, `World`, and the default `Unsorted`) cannot be renamed or deleted, and the engine refuses both with a dedicated error. A rename keeps the Label's id, so Node assignments and Tier membership are unchanged. Names are trimmed, must be non-empty, and must be unique ignoring case, built-in names included, so a custom Label can never share a name with another Label. Creating or renaming to a name already taken is refused with "Label already exists." A rename to the Label's exact current name changes nothing and records no undo step.

A Label that is still on any Node cannot be deleted. The refusal names the Label, the count, and the ids of every Node that uses it, so the UI can mark them. Delete never detaches Labels from Nodes. A deleted Label leaves any Tier it was in.

Every Node has at least one Label. The built-in default Label `Unsorted` (in no Tier) is given to any Node created without a chosen Label, including child Nodes and `@`-mention Stubs. A Historical Event made from an accepted session proposal keeps its own `Historical Event/War` Label. Setting a Node's Labels to an empty set is refused. Replacing one Label with another in one call is still allowed. Schema version 9 upgrades existing Worlds by giving `Unsorted` to every bare Node; Nodes that already have Labels are untouched.
