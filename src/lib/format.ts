import type { Translator } from '../i18n/core'

type Tr = Translator['t']

const titles = new Intl.Collator(undefined, { numeric: true, sensitivity: 'base' })
/** Titles in the order people read them: "11" before "101", capitals and accents beside their plain letters. */
export const byTitle = (a: { title: string }, b: { title: string }) => titles.compare(a.title, b.title)

/** Steam's wording for time played and when. */

export function formatPlaytime(t: Tr, seconds: number): string {
  if (seconds <= 0) return t('library.played.none')
  if (seconds < 60) return t('library.played.underMinute')
  const minutes = Math.round(seconds / 60)
  if (minutes < 120) return t('library.played.minutes', { count: minutes })
  return t('library.played.hours', { hours: (seconds / 3600).toFixed(1) })
}

export function formatLastPlayed(t: Tr, unix: number | null): string {
  if (!unix) return t('library.played.never')
  const days = Math.floor((Date.now() / 1000 - unix) / 86400)
  if (days <= 0) return t('library.played.today')
  if (days === 1) return t('library.played.yesterday')
  if (days < 7) return t('library.played.daysAgo', { count: days })
  return new Date(unix * 1000).toLocaleDateString(undefined, { day: 'numeric', month: 'short' })
}
