# Mentions are a shortcut for creating Edges

status: completed

Typing `@Name` creates an ordinary Edge with the default Predicate "is mentioned", which the user can rename later to something meaningful. There is no separate lightweight link type, so the graph has one relationship model. Removing the mention text removes its Edge only while the Predicate is still the default; once renamed, the Edge is permanent and never auto-deleted. Only a rename makes it permanent: changing its containment, Time State or Certainty does not, so a mention Edge that still has the default Predicate is removed with its mention text whatever else was changed on it.
