import { useEffect, useMemo, useState } from 'react'
import { useT } from '@/i18n'
import { errorText } from '@/lib/bridge'
import { chatSendInvite, onlineLobby } from '@/lib/chat'
import { openStorePage } from '@/lib/window'
import { friendName, useFriends } from '@/hooks/useFriends'
import { Button, Caption, inputCls, Modal } from '@/ui'
import { Face } from '@/ui/Face'
import { ProfileLink, TeamName } from '@/ui/TeamName'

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
        <ul className="grid max-h-80 divide-y divide-border overflow-auto">
          {list.map((f) => {
            const done = sent.includes(f.id)
            const name = friendName(f)
            return (
              <li key={f.id} className="flex items-center gap-2 py-1.5 text-xs">
                <ProfileLink
                  username={f.username}
                  onProfile={() => {
                    onClose()
                    openStorePage(`/user/${encodeURIComponent(f.username)}`)
                  }}
                  className="flex min-w-0 flex-1 items-center gap-2 hover:underline focus-visible:outline-2 focus-visible:outline-primary"
                >
                  <Face url={f.avatarUrl} name={name} className="size-6 text-[10px]" />
                  <span className="min-w-0 truncate font-bold text-foreground">
                    <TeamName username={f.username}>{name}</TeamName>
                  </span>
                </ProfileLink>
                {f.playing || f.online ? (
                  <span className="max-w-32 shrink-0 truncate text-[10px] text-muted-foreground">
                    {f.playing ? t('friends.status.playing', { title: f.playing.title }) : t('friends.status.online')}
                  </span>
                ) : null}
                <Button size="sm" variant={done ? 'ghost' : 'outline'} disabled={!!busy || done} onClick={() => void invite(f.id)} className="shrink-0">
                  {done ? t('friends.inviteFriend.invited') : busy === f.id ? t('friends.inviteFriend.sending') : t('friends.room.send')}
                </Button>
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
