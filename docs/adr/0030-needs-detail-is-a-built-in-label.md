# Needs detail is a built-in Label with its own list

status: built (post-v1 ticket 36). Schema 14 adds the Label; the list, the provisional mark on World Rules and the lore assistant's note are built.

A DM often parks a decision they have not made yet, such as a god's name or where a relic is hidden. A Stub (a Node with only a title) does not cover this, because these Nodes already have content, so nothing flags what is still open.

A built-in Label `Needs detail`, recognised by name like `Session Log` (ADR 0003), marks a Node as provisional. A list beside the Stubs list shows every Node that carries it, and removing the Label closes the item. The Label has no other behaviour in the engine. When local AI arrives, the lore assistant tells the DM when an answer rests on a `Needs detail` Node, so a guess is not mistaken for settled lore.

It marks Nodes only. An open question about an Edge is recorded on one of its Nodes.

**Upgrade.** A World that already has a custom Label named `Needs detail` has it adopted as the built-in one, keeping its Nodes.

**The assistant's note is added by the harness**, from which retrieved Nodes carry the Label, not written by the model. A `Needs detail` World Rule is marked provisional in the pinned text (ADR 0027).
