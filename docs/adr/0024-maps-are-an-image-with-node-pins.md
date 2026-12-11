# Maps are a reference image with Node pins, in a later version

Not in v1; planned for a later version. The README scope still excludes map drawing and battlemaps.

A Map is a reference image (a path or URL, never stored in the World file, like other images) with Nodes pinned at positions on it. A Map belongs to the Node it depicts, such as a continent, and a Node can be pinned on several Maps (a continent map and a city map). Maps follow containment: zooming into a pinned child can open the child's own Map, so containment (ADR 0015) stays the one source of hierarchy.

A pin is only a position. There is no scale, distance or travel-time logic, and the DM brings the image, so this does not turn the app into a map editor.

Until then, record size and layout as trait bullets on the Node.
