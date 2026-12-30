"""The kinds of relationship the training Worlds have, and what their two ends are."""
PAIRS = {
    "person-faction": ("a person", "a group"), "person-settlement": ("a person", "a settlement"),
    "person-person": ("a person", "another person"), "person-object": ("a person", "a named item"),
    "person-site": ("a person", "a place of interest such as an inn or shrine"),
    "faction-settlement": ("a group", "a settlement"), "faction-faction": ("a group", "another group"),
    "faction-object": ("a group", "a named item"), "faction-person": ("a group", "a person"),
    "object-site": ("a named item", "a place where it is"), "creature-site": ("a beast", "a place"),
    "person-event": ("a person", "a past event"), "event-settlement": ("a past event", "a settlement"),
}
