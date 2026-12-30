import { ArrowClockwise } from "@phosphor-icons/react";
import { useEffect, useState } from "react";
import { ApiError } from "../lib/api";
import { isStale, reloadOnce } from "../lib/updated";
import { Button, ErrorNote, Page, Skeleton } from ".";

/** When a screen can't be shown. Only sentences written for people appear here; the rest goes to the console. */
export function Broken({ error }: { error: unknown }) {
  const stale = isStale(error);
  const [stuck, setStuck] = useState(!stale);
  useEffect(() => { console.error(error); if (stale && !reloadOnce()) setStuck(true); }, [error, stale]);
  if (!stuck) return <Page title="Getting the new version"><Skeleton /></Page>;
  return (
    <Page title="That didn't work">
      <ErrorNote>{error instanceof ApiError ? error.message : stale ? "Part of the app didn't load." : "Something went wrong on this page."}</ErrorNote>
      <div><Button kind="main" icon={<ArrowClockwise size={20} />} onClick={() => location.reload()}>Try again</Button></div>
    </Page>
  );
}
