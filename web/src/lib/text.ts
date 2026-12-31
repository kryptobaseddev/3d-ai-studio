export function ago(seconds: number) {
  const m = Math.round((Date.now() / 1000 - seconds) / 60);
  if (m < 1) return "just now";
  if (m < 60) return `${m} min ago`;
  if (m < 60 * 24) return `${Math.round(m / 60)} h ago`;
  return new Date(seconds * 1000).toLocaleDateString(undefined, { day: "numeric", month: "short" });
}
export const duration = (m: number) => (m >= 60 ? `${Math.floor(m / 60)} h ${m % 60} min` : `${m} min`);
/** "phone_stand-v2.stl" as a person would say it. */
export const nice = (file: string) => file.replace(/\.(gcode\.)?[a-z0-9]{2,4}$/i, "").replace(/[_+]+/g, " ").trim() || file;
/** The kind of device and browser, in a few fixed words. */
export const browser = (ua: string | null | undefined) => {
  const a = ua ?? "";
  const what = /iPhone/.test(a) ? "iPhone" : /iPad/.test(a) ? "iPad" : /Android/.test(a) ? "Android" : /Mac/.test(a) ? "Mac" : /Windows/.test(a) ? "Windows PC" : "Computer";
  return `${what}, ${/Firefox/.test(a) ? "Firefox" : /Edg/.test(a) ? "Edge" : /Chrome|CriOS/.test(a) ? "Chrome" : "Safari"}`;
};
