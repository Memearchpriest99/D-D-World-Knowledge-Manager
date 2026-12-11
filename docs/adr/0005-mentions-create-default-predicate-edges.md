# Mentions are a shortcut for creating Edges

status: completed

Typing `@Name` creates an ordinary Edge with the default Predicate "is mentioned", which the user can rename later to something meaningful. There is no separate lightweight link type, so the graph has one relationship model. Removing the mention text removes its Edge only while the Predicate is still the default; once renamed, the Edge is permanent and never auto-deleted. Only a rename makes it permanent: changing its containment, Time State or Certainty does not, so a mention Edge that still has the default Predicate is removed with its mention text whatever else was changed on it.

A mention Edge is created only for a mention that a save newly adds, compared with the text before the save. If the DM deletes a mention Edge by hand, it stays deleted while the mention is unchanged; re-adding the mention recreates it. Reversing an Edge (Reverse direction) clears its mention flag: a reversed Edge is the DM's own and is no longer a mention Edge, so removing its mention text never removes it.
