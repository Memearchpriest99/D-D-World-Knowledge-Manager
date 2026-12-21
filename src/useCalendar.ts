import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { Calendar } from "./calendar";
import { useWorldRevision } from "./WorldRevision";

// The one place the calendar is read (ticket 01). A World without a calendar reads as null.
export function readCalendar(worldPath: string): Promise<Calendar | null> {
  return invoke<Calendar | null>("read_calendar", { worldPath });
}

// The World's calendar, read again on every write: a calendar edit can change which views show dates at all.
// A read that fails reads as no calendar, so the views hide date controls rather than break.
export function useCalendar(worldPath: string): Calendar | null {
  const { revision } = useWorldRevision();
  const [calendar, setCalendar] = useState<Calendar | null>(null);
  useEffect(() => {
    let current = true;
    readCalendar(worldPath)
      .then((found) => {
        if (current) setCalendar(found);
      })
      .catch(() => {
        if (current) setCalendar(null);
      });
    return () => {
      current = false;
    };
  }, [worldPath, revision]);
  return calendar;
}
