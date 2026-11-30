# Labels are plain, user-extendable tags

A Node has one or more Labels stored in a join table, and every Node shares the same index-card shape. Labels carry no required fields and no behaviour, except that `Session Log` is recognised by name. Users may create their own Labels. This is deliberately not a per-class schema: it keeps relabelling free (Town to City) at the cost of no per-class validation.
