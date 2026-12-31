import { ArrowClockwise } from "@phosphor-icons/react";
import { useEffect, useState } from "react";
import { ApiError, brand } from "../lib/api";
import { look, useBack, useReach } from "../lib/reach";
import { forgetPlace } from "../lib/place";
import { isStale, reloadOnce } from "../lib/updated";
import { Button, ErrorNote, Page, Skeleton } from ".";

const WORDS = { device: "This device is offline.", updating: "It is updating.", starting: "It is starting.", unknown: "It may be switched off, or this device may be on another network." };

/** When a screen can't be shown. Only sentences written for people appear here; the rest goes to the console. */
export function Broken({ error }: { error: unknown }) {
  const stale = isStale(error);
  const [stuck, setStuck] = useState(!stale);
  useEffect(() => { console.error(error); if (stale && !reloadOnce()) setStuck(true); }, [error, stale]);
  const { away } = useReach();
  useEffect(() => { void look(true); }, []);
  useEffect(() => { if (!away && stuck) forgetPlace(); }, [away, stuck]);         // the next start should not lead here again
  useBack(() => location.reload());
  if (away) return <Page title={`Can't reach ${brand.name}`}><p>{WORDS[away]} This page opens by itself when it is back.</p></Page>;
  if (!stuck) return <Page title="Getting the new version"><Skeleton /></Page>;
  return (
    <Page title="That didn't work">
      <ErrorNote>{error instanceof ApiError ? error.message : stale ? "Part of the app didn't load." : "Something went wrong on this page."}</ErrorNote>
      <div><Button kind="main" icon={<ArrowClockwise size={20} />} onClick={() => location.reload()}>Try again</Button></div>
      <p><a href="/report">Report this problem</a></p>
    </Page>
  );
}
