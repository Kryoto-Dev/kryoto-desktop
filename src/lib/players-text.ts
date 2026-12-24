import type { Translator } from '../i18n/core'

/** How Playing now and Played say time (library/PlayersHere.tsx), in kryo.to's words (components/playtime/players-here.tsx). */

export function hoursText(t: Translator['t'], h: number): string {
  if (h <= 0) return t('downloads.time.minutes', { count: 0 })
  if (h < 1) return t('downloads.time.minutes', { count: Math.max(1, Math.round(h * 60)) })
  return h >= 100 ? t('downloads.time.hours', { count: Math.round(h) }) : t('downloads.time.hours', { count: h })
}

export function sinceText(t: Translator['t'], iso: string, now: number): string {
  const minutes = Math.max(1, Math.round((now - new Date(iso).getTime()) / 60_000))
  return minutes < 60 ? t('downloads.time.minutes', { count: minutes }) : t('downloads.took.hoursMinutes', { hours: Math.floor(minutes / 60), minutes: String(minutes % 60).padStart(2, '0') })
}

export function agoText(t: Translator['t'], iso: string, now: number): string {
  const minutes = Math.round((now - new Date(iso).getTime()) / 60_000)
  if (minutes < 1) return t('library.ago.now')
  if (minutes < 60) return t('library.ago.minutes', { count: minutes })
  const hours = Math.floor(minutes / 60)
  if (hours < 24) return t('library.ago.hours', { count: hours })
  const days = Math.floor(hours / 24)
  return days === 1 ? t('library.ago.yesterday') : days < 30 ? t('library.played.daysAgo', { count: days }) : new Date(iso).toLocaleDateString(undefined, { day: 'numeric', month: 'short' })
}
