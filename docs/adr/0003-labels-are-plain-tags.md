# Labels are plain, user-extendable tags

status: completed

A Node has one or more Labels stored in a join table, and every Node shares the same index-card shape. Labels carry no required fields and no behaviour, except that built-in Labels such as `Session Log` are recognised by name. Users may create their own Labels. This is deliberately not a per-class schema: it keeps relabelling free (Town to City) at the cost of no per-class validation.
