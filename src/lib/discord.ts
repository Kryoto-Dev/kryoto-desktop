import { useEffect, useState } from 'react'
import type { Translator } from '@/i18n/core'
import { call, on } from '@/lib/bridge'

/**
 * What Discord shows for each game, from one place (src-tauri discord_rpc/).
 * The game page, Properties, Settings and the Manage menu all read this.
 */

export type DiscordGame = {
  id: string
  title: string
  /** Why it is not shown as itself. */
  why: 'off' | 'game' | 'hidden' | 'adult' | null
  playing: boolean
  /** It is on Discord this moment. */
  now: boolean
  /** The player chose something for this game that differs from Settings. */
  set: boolean
}

export type DiscordOverview = { on: boolean; open: boolean; games: DiscordGame[] }

let current: DiscordOverview | null = null
const subscribers = new Set<(v: DiscordOverview) => void>()

function load() {
  void call<DiscordOverview>('discord_games_status')
    .then((v) => {
      current = v
      subscribers.forEach((s) => s(v))
    })
    .catch(() => {})
}

let listening = false
function listen() {
  if (listening) return
  listening = true
  void on('discord-status', load)
  void on('library-changed', load)
}

export const discordGames = {
  /** Show or hide one game, wherever the player flipped it. */
  set: (id: string, show: boolean) => call<void>('discord_game_set', { id, show }).then(load),
}

export function useDiscord(): DiscordOverview | null {
  const [v, setV] = useState(current)
  useEffect(() => {
    listen()
    subscribers.add(setV)
    load()
    return () => {
      subscribers.delete(setV)
    }
  }, [])
  return v
}

/** The words for a game, and what they mean if the player hovers. */
export function discordWords(t: Translator['t'], g: DiscordGame, open: boolean): { text: string; tip: string } {
  if (g.why === 'off') return { text: t('game.discord.offEverywhere'), tip: t('game.discord.offEverywhereTip') }
  if (g.why === 'game') return { text: t('game.discord.offForGame'), tip: t('game.discord.offForGameTip') }
  if (g.why === 'hidden') return { text: t('game.discord.hiddenGame'), tip: t('game.discord.hiddenGameTip') }
  if (g.why === 'adult') {
    const text = g.now ? t('game.discord.adultNow') : t('game.discord.adult')
    return { text, tip: t('game.discord.adultTip') }
  }
  if (g.now) return { text: t('game.discord.now'), tip: t('game.discord.nowTip') }
  if (g.playing) return { text: t('game.discord.onceOpen'), tip: t('game.discord.onceOpenTip') }
  return { text: open ? t('game.discord.shown') : t('game.discord.shownNotOpen'), tip: t('game.discord.shownTip') }
}
