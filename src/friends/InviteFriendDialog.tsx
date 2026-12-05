import { useEffect, useMemo, useState } from 'react'
import { useT } from '@/i18n'
import { artSrc } from '@/lib/art'
import { errorText } from '@/lib/bridge'
import { chatSendInvite, onlineLobby } from '@/lib/chat'
import { friendName, useFriends } from '@/hooks/useFriends'
import { Caption, inputCls, Modal } from '@/ui'

/**
 * Invite to play, from a game (Suggestion #134, like Steam's): pick a friend,
 * and they get the game's invite card in chat, with Join (and the Steam
 * lobby when Kryoto Online reports one, so Join puts them straight in). The
 * other way in is InvitePicker, from a chat: pick the game.
 */
export function InviteFriendDialog({ game, onClose }: { game: { id: string; slug: string; title: string }; onClose: () => void }) {
  const t = useT()
  const state = useFriends()
  const [query, setQuery] = useState('')
  const [lobby, setLobby] = useState<{ lobby: string; hostSteamId: string } | null>(null)
  const [busy, setBusy] = useState<string | null>(null)
  const [sent, setSent] = useState<string[]>([])
  const [error, setError] = useState<string | null>(null)

  useEffect(() => {
    void onlineLobby(game.id)
      .then((l) => setLobby(l ?? null))
      .catch(() => {})
  }, [game.id])

  const list = useMemo(() => {
    const q = query.trim().toLowerCase()
    return (state?.friends ?? [])
      .filter((f) => !q || friendName(f).toLowerCase().includes(q) || f.username.toLowerCase().includes(q))
      .sort((a, b) => Number(!!b.playing || !!b.online) - Number(!!a.playing || !!a.online) || friendName(a).localeCompare(friendName(b)))
      .slice(0, 80)
  }, [state, query])

  const invite = async (id: string) => {
    setBusy(id)
    setError(null)
    try {
      await chatSendInvite(id, { slug: game.slug, title: game.title, steamLobby: lobby?.lobby ?? '', hostSteamId: lobby?.hostSteamId ?? '' })
      setSent((s) => [...s, id])
    } catch (e) {
      setError(errorText(e))
    } finally {
      setBusy(null)
    }
  }

  return (
    <Modal title={t('friends.inviteFriend.title', { title: game.title })} onClose={onClose}>
      <div className="grid gap-3">
        <input className={inputCls} placeholder={t('friends.inviteFriend.searchPlaceholder')} value={query} onChange={(e) => setQuery(e.target.value)} aria-label={t('friends.inviteFriend.searchPlaceholder')} autoFocus />
        {lobby ? <Caption>{t('friends.inviteFriend.steamLobbyHint')}</Caption> : null}
        {state === null ? <p className="text-xs text-muted-foreground">{t('friends.inviteFriend.loading')}</p> : null}
        {state && list.length === 0 ? <p className="text-xs text-muted-foreground">{query ? t('friends.inviteFriend.noMatch') : t('friends.inviteFriend.noFriends')}</p> : null}
        <ul className="grid max-h-80 gap-1 overflow-auto">
          {list.map((f) => {
            const done = sent.includes(f.id)
            return (
              <li key={f.id}>
                <button
                  type="button"
                  disabled={!!busy || done}
                  onClick={() => void invite(f.id)}
                  className="kryo-pill flex w-full items-center gap-2 px-2 py-1.5 text-left text-xs text-foreground hover:bg-secondary disabled:opacity-60"
                >
                  {f.avatarUrl ? <img src={artSrc(f.avatarUrl) ?? undefined} alt="" className="kryo-pill size-6 object-cover" /> : <span className="kryo-pill size-6 bg-secondary" aria-hidden />}
                  <span className="min-w-0 grow truncate">{friendName(f)}</span>
                  <span className="shrink-0 text-[10px] text-muted-foreground">
                    {done ? t('friends.inviteFriend.invited') : busy === f.id ? t('friends.inviteFriend.sending') : f.playing ? t('friends.status.playing', { title: f.playing.title }) : f.online ? t('friends.status.online') : ''}
                  </span>
                </button>
              </li>
            )
          })}
        </ul>
        {error ? (
          <p role="alert" className="text-xs text-destructive">
            {error}
          </p>
        ) : null}
      </div>
    </Modal>
  )
}
