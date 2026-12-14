import { useEffect, useMemo, useState } from 'react'
import { useI18n } from '@/i18n'
import { Search } from '@/ui/pixel-icons'
import { artSrc, artTint } from '@/lib/art'
import { adultBlur, useShowAdult } from '@/lib/adult'
import { errorText } from '@/lib/bridge'
import { chatSendInvite, onlineLobby } from '@/lib/chat'
import { Caption, inputCls, Modal } from '@/ui'
import { Picture, TitleCard } from '@/ui/Picture'

/** A game in your library you can invite someone to; `nsfw` is the library's own flag (Art blurs by it). */
export type InviteGame = { id: string; slug: string; title: string; cover: string | null; nsfw: boolean; running: boolean }

/**
 * Pick a game from your library to invite someone to. A game you are playing
 * comes first, and when Kryoto Online reports the Steam lobby you are in, the
 * invite carries it so "Join" puts them straight into it.
 */
export function InvitePicker({
  peer,
  games,
  onClose,
  onSent,
}: {
  peer: { id: string; name: string }
  games: InviteGame[]
  onClose: () => void
  onSent: () => void
}) {
  const { t } = useI18n()
  const [query, setQuery] = useState('')
  const [lobbies, setLobbies] = useState<Record<string, { lobby: string; hostSteamId: string }>>({})
  const [error, setError] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const showAdult = useShowAdult()

  useEffect(() => {
    for (const g of games.filter((g) => g.running)) {
      void onlineLobby(g.id)
        .then((l) => l && setLobbies((m) => ({ ...m, [g.id]: l })))
        .catch(() => {})
    }
  }, [games])

  const list = useMemo(() => {
    const q = query.trim().toLowerCase()
    return games
      .filter((g) => !q || g.title.toLowerCase().includes(q))
      .sort((a, b) => Number(b.running) - Number(a.running) || a.title.localeCompare(b.title))
      .slice(0, 60)
  }, [games, query])

  const send = async (g: InviteGame) => {
    setBusy(true)
    setError(null)
    try {
      const lobby = lobbies[g.id]
      await chatSendInvite(peer.id, { slug: g.slug, title: g.title, steamLobby: lobby?.lobby ?? '', hostSteamId: lobby?.hostSteamId ?? '' })
      onSent()
    } catch (e) {
      setError(errorText(e))
    } finally {
      setBusy(false)
    }
  }

  return (
    <Modal title={t('friends.invitePicker.title', { name: peer.name })} onClose={onClose}>
      <label className="relative block">
        <Search className="pointer-events-none absolute left-3 top-1/2 size-3.5 -translate-y-1/2 text-muted-foreground" aria-hidden />
        <input
          autoFocus
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          placeholder={t('friends.invitePicker.search')}
          aria-label={t('friends.invitePicker.search')}
          className={`${inputCls} pl-9`}
        />
      </label>
      {error ? <p className="text-xs text-destructive">{error}</p> : null}
      {list.length === 0 ? (
        <p className="py-6 text-center text-xs text-muted-foreground">
          {games.length === 0 ? t('friends.invitePicker.empty') : t('friends.common.nothingMatches')}
        </p>
      ) : (
        <ul className="grid max-h-80 gap-1 overflow-auto">
          {list.map((g) => (
            <li key={g.id}>
              <button
                type="button"
                disabled={busy}
                onClick={() => void send(g)}
                className="kryo-radius flex w-full items-center gap-3 px-2 py-1.5 text-left text-xs text-foreground transition-colors hover:bg-secondary disabled:opacity-50"
              >
                <Picture
                  src={artSrc(g.cover)}
                  tint={artTint([g.cover])}
                  blur={adultBlur(g.nsfw, showAdult)}
                  cells={false}
                  className="kryo-radius h-10 w-7 shrink-0"
                  // Too small for the whole title (it is beside it): its initial, as Face does for people.
                  fallback={
                    <span aria-hidden>
                      <TitleCard title={g.title.slice(0, 1).toUpperCase()} className="px-0" />
                    </span>
                  }
                />
                <span className="grid min-w-0">
                  <span className="truncate">{g.title}</span>
                  {g.running ? (
                    <span className="text-[10px] text-primary">
                      {lobbies[g.id] ? t('friends.invitePicker.playingLobby') : t('friends.invitePicker.playing')}
                    </span>
                  ) : null}
                </span>
              </button>
            </li>
          ))}
        </ul>
      )}
      <Caption>{t('friends.invitePicker.hint')}</Caption>
    </Modal>
  )
}
