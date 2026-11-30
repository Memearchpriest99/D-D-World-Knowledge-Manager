import { useState } from "react";
import { RestoreDialog, type RestoredWorld } from "./RestoreDialog";
import { useFlushRegistry } from "./FlushContext";
import { flushThen } from "./flush";

// The World header controls (ticket 30): Restore an earlier version, and Close World. Both save pending
// card typing first. Closing and restoring are App's business; this only asks for them.
export function WorldMenu({
  worldPath,
  onClose,
  onRestored,
}: {
  worldPath: string;
  onClose: () => Promise<void>;
  onRestored: (world: RestoredWorld, when: string) => void;
}) {
  const flushes = useFlushRegistry();
  const [restoring, setRestoring] = useState(false);

  return (
    <div className="world-menu">
      <button type="button" onClick={() => setRestoring(true)}>
        Restore an earlier version…
      </button>
      <button type="button" onClick={() => void flushThen(flushes, onClose)}>
        Close World
      </button>
      {restoring && (
        <RestoreDialog
          worldPath={worldPath}
          onClosed={() => setRestoring(false)}
          onRestored={onRestored}
        />
      )}
    </div>
  );
}
