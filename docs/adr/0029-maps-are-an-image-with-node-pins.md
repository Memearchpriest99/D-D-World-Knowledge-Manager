# Maps are a reference image with Node pins, in a later version

status: pending

Not in v1; planned for a later version. The README scope still excludes map drawing and battlemaps.

A Map is a reference image (a local file path, never stored in the World file) with Nodes pinned at positions on it. A Map belongs to the Node it depicts, such as a continent, and a Node can be pinned on several Maps (a continent map and a city map). Maps follow containment: zooming into a pinned child can open the child's own Map, so containment (ADR 0015) stays the one source of hierarchy.

A pin is only a position. There is no scale, distance or travel-time logic, and the DM brings the image, so this does not turn the app into a map editor.

Until then, record size and layout as trait bullets on the Node.

**Local paths only.** A URL would make the app fetch from the network, against ADR 0006's local-only rule, so Maps accept local files only. The path is stored relative to the World file where the image sits beside or below it, otherwise absolute. If the image is missing the Map shows an "image not found" state and keeps its pins.

**Pin positions** are stored as fractions of the image's width and height (0 to 1), so replacing the image with one of a different size keeps the pins in place. A pin is not an Edge and is not part of the graph or any embedding. A Node can be pinned on a Map whether or not it is inside the Map's Node. Deleting a Node removes its Maps and pins, and undo restores them (ADR 0020).

## Known gaps

- No other ADR defines images, so the other images this one says it matches are not recorded anywhere yet.
