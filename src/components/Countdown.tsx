import { useEffect, useState } from "react";

export type Urgency = "ok" | "soon" | "urgent" | "expired";

const HOUR = 3600_000;
const DAY = 24 * HOUR;

export function countdown(
  expiresAt: number,
  now: number,
): { text: string; urgency: Urgency } {
  const left = expiresAt - now;
  if (left <= 0) return { text: "Expired", urgency: "expired" };
  const days = Math.floor(left / DAY);
  const hours = Math.floor((left % DAY) / HOUR);
  const minutes = Math.floor((left % HOUR) / 60_000);
  let text: string;
  if (days > 0) {
    text = `Expires in ${days} ${days === 1 ? "day" : "days"} ${hours} h`;
  } else if (hours > 0) {
    text = `Expires in ${hours} h ${minutes} min`;
  } else {
    text = `Expires in ${Math.max(minutes, 1)} min`;
  }
  const urgency: Urgency = left < DAY ? "urgent" : left < 2 * DAY ? "soon" : "ok";
  return { text, urgency };
}

export const Countdown = ({ expiresAt }: { expiresAt: string }) => {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const id = setInterval(() => setNow(Date.now()), 60_000);
    return () => clearInterval(id);
  }, []);
  const { text, urgency } = countdown(new Date(expiresAt).getTime(), now);
  return <span className={`countdown countdown-${urgency}`}>{text}</span>;
};
