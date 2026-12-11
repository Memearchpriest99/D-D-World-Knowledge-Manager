# Height tiers are a World setting that references Labels

status: completed

Tree mode sorts Nodes into horizontal bands by height (World, Planet, Continent, Country/Kingdom, City, Town/Village, Dungeon/POI by default). The order, colours and tier names live in a per-World tier list, and each tier is a set of Labels, so Labels themselves stay plain tags (ADR 0003). A Node's tier is the highest tier among its Labels; a Node with no tiered Label sits one band below its container. A containment Edge whose child is in a higher tier than its container is allowed but flagged with a warning marker. The default tiers can have custom Labels assigned to them; reordering, adding and deleting tiers are deferred. A built-in Label "World" is added for the top tier.

A Node with no tiered Label and no containment container is **unplaced**: Tree mode shows it in a separate unplaced area, not in a band. The tier walk follows first containers iteratively and treats a loop in damaged data as unplaced rather than looping. The built-in "World" Label follows ADR 0003: it cannot be renamed or deleted, and being in the top tier does not change that.
