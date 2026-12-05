/** How Playing now and Played say time (library/PlayersHere.tsx), in kryo.to's words (components/playtime/players-here.tsx). */

export function hoursText(h: number): string {
  if (h <= 0) return '0 min'
  if (h < 1) return `${Math.max(1, Math.round(h * 60))} min`
  return h >= 100 ? `${Math.round(h).toLocaleString('en')} h` : `${h.toLocaleString('en')} h`
}

export function sinceText(iso: string, now: number): string {
  const minutes = Math.max(1, Math.round((now - new Date(iso).getTime()) / 60_000))
  return minutes < 60 ? `${minutes} min` : `${Math.floor(minutes / 60)} h ${String(minutes % 60).padStart(2, '0')} min`
}

export function agoText(iso: string, now: number): string {
  const minutes = Math.round((now - new Date(iso).getTime()) / 60_000)
  if (minutes < 1) return 'just now'
  if (minutes < 60) return `${minutes} min ago`
  const hours = Math.floor(minutes / 60)
  if (hours < 24) return `${hours} h ago`
  const days = Math.floor(hours / 24)
  return days === 1 ? 'yesterday' : days < 30 ? `${days} days ago` : new Date(iso).toLocaleDateString(undefined, { day: 'numeric', month: 'short' })
}
